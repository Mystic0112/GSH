//! Comandos da CLI sobre o mesmo runner local do painel Tasks.
use std::path::Path;

use base64::prelude::{Engine, BASE64_STANDARD};
use serde_json::{json, Value};

use crate::{labels, tasks, Shell};

fn is_active(run: &tasks::TaskRun) -> bool {
    matches!(run.status.as_str(), "running" | "stopping")
}

fn page_output(output: &str, args: &Value) -> Value {
    let rows: Vec<_> = output.lines().collect();
    let total = rows
        .iter()
        .rposition(|row| !row.is_empty())
        .map_or(0, |last| last + 1);
    let requested = args
        .get("lines")
        .and_then(Value::as_u64)
        .filter(|count| *count > 0)
        .unwrap_or(100);
    let limit = requested.min(2000) as usize;
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
    let offset = usize::try_from(offset).unwrap_or(usize::MAX);
    let range = if args.get("fromStart").and_then(Value::as_bool) == Some(true) {
        let start = offset.min(total);
        start..start.saturating_add(limit).min(total)
    } else {
        let end = total.saturating_sub(offset);
        end.saturating_sub(limit)..end
    };
    let selected = rows.get(range).unwrap_or_default();
    json!({
        "text": BASE64_STANDARD.encode(selected.join("\n")),
        "lines": selected.len(),
        "total": total,
        "truncated": requested > 2000,
    })
}

impl Shell {
    pub(crate) fn cli_task(&self, cmd: &str, root: &Path, args: &Value) -> Result<Value, String> {
        let workspace = tasks::workspace_key(root);
        let history = self.task_runner.workspace_history(&workspace);
        let latest = |id: &str| history.iter().find(|run| run.task_id == id);

        if cmd == "tasks-list" {
            return tasks::load(root).map(|definitions| json!(definitions));
        }
        if cmd == "list-tasks" {
            let detected = crate::task_discovery::discover(root);
            return tasks::load(root).map(|definitions| {
                Value::Array(definitions.into_iter().map(|task| {
                    let run = latest(&task.id);
                    json!({
                        "id": task.id, "label": task.label,
                        "source": if detected.contains(&task) { "detected" } else { "manual" },
                        "running": run.is_some_and(is_active),
                        "hasOutput": run.is_some(),
                        "profiles": task.profiles.into_iter().map(|profile| profile.name).collect::<Vec<_>>(),
                        "keys": task.interactive_keys.into_iter().map(|key| key.key).collect::<Vec<_>>(),
                    })
                }).collect())
            });
        }

        let id = args
            .get("target")
            .or_else(|| args.get("id"))
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or(labels::CLI_TASK_MISSING_ID)?;
        if cmd == "read-task" {
            let run = latest(id).ok_or_else(|| labels::cli_task_no_output(id))?;
            return Ok(page_output(&run.output, args));
        }
        let definition = tasks::load(root)?
            .into_iter()
            .find(|task| task.id == id)
            .ok_or_else(|| labels::cli_task_unknown(id))?;
        if cmd == "tasks-show" {
            let runs: Vec<_> = history.iter().filter(|run| run.task_id == id).collect();
            return Ok(json!({"task":definition,"runs":runs}));
        }

        let active = latest(id).filter(|run| is_active(run));
        let running = match cmd {
            "run-task" => {
                let profile = args
                    .get("profile")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty());
                if let Some(profile) = profile
                    .filter(|name| !definition.profiles.iter().any(|item| item.name == *name))
                {
                    return Err(labels::cli_task_unknown_profile(id, profile));
                }
                if let Some(run) = active {
                    if args.get("restart").and_then(Value::as_bool) != Some(true) {
                        return Err(labels::cli_task_already_running(id));
                    }
                    self.task_runner.restart_profile(
                        &run.id,
                        definition,
                        root.to_path_buf(),
                        profile.map(str::to_owned),
                    )?;
                } else {
                    self.task_runner.start_profile(definition, root, profile)?;
                }
                true
            }
            "stop-task" => {
                let run = active.ok_or_else(|| labels::cli_task_not_running(id))?;
                self.task_runner.cancel(&run.id)?;
                false
            }
            "restart-task" => {
                if let Some(run) = active {
                    self.task_runner
                        .restart(&run.id, definition, root.to_path_buf())?;
                } else {
                    self.task_runner.start(definition, root)?;
                }
                true
            }
            "send-task-key" => {
                let key = args
                    .get("key")
                    .and_then(Value::as_str)
                    .filter(|key| !key.is_empty())
                    .ok_or(labels::CLI_TASK_MISSING_KEY)?;
                let run = active.ok_or_else(|| labels::cli_task_not_running(id))?;
                self.task_runner.send_key(&run.id, key)?;
                true
            }
            _ => return Err(labels::CLI_TASK_UNKNOWN_COMMAND.into()),
        };
        Ok(json!({"taskId":id,"running":running}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_output_can_be_paged_from_either_end() {
        let data = page_output("a\nb\nc\nd\n", &json!({"lines":2,"offset":1}));
        assert_eq!(
            data,
            json!({"text":"Ygpj","lines":2,"total":4,"truncated":false})
        );
        let data = page_output(
            "a\nb\nc\nd\n",
            &json!({"lines":1,"offset":1,"fromStart":true}),
        );
        assert_eq!(data.get("text"), Some(&json!("Yg==")));
        let data = page_output("a", &json!({"offset":u64::MAX,"lines":2001}));
        assert_eq!(
            data,
            json!({"text":"","lines":0,"total":1,"truncated":true})
        );
    }
}
