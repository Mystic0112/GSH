//! Descoberta e execução local de tasks declaradas em `.gsh/tasks.json`.

use crate::task_discovery::discover;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

const HISTORY_LIMIT: usize = 20;

pub fn workspace_key(root: &Path) -> String {
    std::fs::canonicalize(root).map_or_else(
        |_| root.to_string_lossy().into_owned(),
        |path| path.to_string_lossy().into_owned(),
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDefinition {
    pub id: String,
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default, rename = "interactiveKeys")]
    pub interactive_keys: Vec<InteractiveKey>,
    #[serde(default)]
    pub profiles: Vec<TaskProfile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractiveKey {
    pub label: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskProfile {
    pub name: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRun {
    pub id: String,
    pub task_id: String,
    pub workspace: String,
    pub status: String,
    pub started_at_ms: u128,
    pub finished_at_ms: Option<u128>,
    pub exit_code: Option<i32>,
    pub output: String,
    #[serde(skip)]
    profile: Option<String>,
}

#[derive(Default)]
struct State {
    history: VecDeque<TaskRun>,
    children: BTreeMap<String, Arc<Mutex<Child>>>,
    inputs: BTreeMap<String, Arc<Mutex<ChildStdin>>>,
    starting: BTreeSet<(String, String)>,
}

#[derive(Clone, Default)]
pub struct TaskRunner(Arc<Mutex<State>>);

impl TaskRunner {
    pub fn history(&self) -> Vec<TaskRun> {
        self.0
            .lock()
            .map_or_else(|_| Vec::new(), |s| s.history.iter().cloned().collect())
    }

    pub fn workspace_history(&self, workspace: &str) -> Vec<TaskRun> {
        self.0.lock().map_or_else(
            |_| Vec::new(),
            |state| {
                state
                    .history
                    .iter()
                    .filter(|run| run.workspace == workspace)
                    .cloned()
                    .collect()
            },
        )
    }

    pub fn start(&self, definition: TaskDefinition, root: &Path) -> Result<String, String> {
        self.start_profile(definition, root, None)
    }

    pub fn start_profile(
        &self,
        definition: TaskDefinition,
        root: &Path,
        profile_name: Option<&str>,
    ) -> Result<String, String> {
        let cwd = definition
            .cwd
            .as_deref()
            .map_or_else(|| root.to_path_buf(), |path| root.join(path));
        if !cwd.is_dir() {
            return Err(format!(
                "task working directory does not exist: {}",
                cwd.display()
            ));
        }
        let workspace = workspace_key(root);
        let start_key = (workspace.clone(), definition.id.clone());
        {
            let mut state = self
                .0
                .lock()
                .map_err(|_| "task state is unavailable".to_owned())?;
            let active = state.history.iter().any(|run| {
                run.task_id == definition.id
                    && run.workspace == workspace
                    && state.children.contains_key(&run.id)
            });
            if active || !state.starting.insert(start_key.clone()) {
                return Err("task is already running".to_owned());
            }
        }
        let mut command = Command::new(&definition.command);
        command.args(&definition.args);
        let profile = profile_name
            .and_then(|name| {
                definition
                    .profiles
                    .iter()
                    .find(|profile| profile.name == name)
            })
            .or_else(|| definition.profiles.first());
        if let Some(profile) = profile {
            command.args(&profile.args);
        }
        command
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        command.process_group(0);
        let child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                if let Ok(mut state) = self.0.lock() {
                    state.starting.remove(&start_key);
                }
                return Err(format!("cannot start task: {error}"));
            }
        };
        let child_id = child.id();
        let child = Arc::new(Mutex::new(child));
        let id = format!("{}-{child_id}", now_ms());
        let run = TaskRun {
            id: id.clone(),
            task_id: definition.id,
            workspace,
            status: "running".into(),
            started_at_ms: now_ms(),
            finished_at_ms: None,
            exit_code: None,
            output: String::new(),
            profile: profile.map(|profile| profile.name.clone()),
        };
        {
            let mut state = self
                .0
                .lock()
                .map_err(|_| "task state is unavailable".to_owned())?;
            state.starting.remove(&start_key);
            state.children.insert(id.clone(), Arc::clone(&child));
            if let Some(input) = child
                .lock()
                .ok()
                .and_then(|mut process| process.stdin.take())
            {
                state.inputs.insert(id.clone(), Arc::new(Mutex::new(input)));
            }
            state.history.push_front(run);
            trim_history(&mut state);
        }
        let stdout = child.lock().ok().and_then(|mut c| c.stdout.take());
        let stderr = child.lock().ok().and_then(|mut c| c.stderr.take());
        let runner = self.clone();
        let run_id = id.clone();
        thread::spawn(move || {
            if let Some(stream) = stdout {
                spawn_reader(stream, runner.clone(), run_id.clone());
            }
            if let Some(stream) = stderr {
                spawn_reader(stream, runner.clone(), run_id.clone());
            }
            let result = loop {
                let waited = child
                    .lock()
                    .map_err(|_| "task process lock failed".to_owned())
                    .and_then(|mut process| process.try_wait().map_err(|error| error.to_string()));
                match waited {
                    Ok(Some(status)) => break Ok(status),
                    Ok(None) => thread::sleep(std::time::Duration::from_millis(50)),
                    Err(error) => break Err(error),
                }
            };
            runner.finish(&run_id, result);
        });
        Ok(id)
    }

    pub fn cancel(&self, run_id: &str) -> Result<(), String> {
        let child = {
            let mut state = self
                .0
                .lock()
                .map_err(|_| "task state is unavailable".to_owned())?;
            let child = state
                .children
                .get(run_id)
                .cloned()
                .ok_or_else(|| "task run is not active".to_owned())?;
            let run = state
                .history
                .iter_mut()
                .find(|run| run.id == run_id)
                .ok_or_else(|| "task run is not active".to_owned())?;
            run.status = "stopping".into();
            child
        };
        #[cfg(unix)]
        let result = {
            let pid = child
                .lock()
                .map_err(|_| "task process lock failed".to_owned())?
                .id();
            i32::try_from(pid)
                .map_err(|_| "task process id is out of range".to_owned())
                .and_then(|pid| {
                    let sent = unsafe { libc::kill(-pid, libc::SIGTERM) };
                    if sent == 0 {
                        Ok(())
                    } else {
                        Err(format!(
                            "cannot stop task: {}",
                            std::io::Error::last_os_error()
                        ))
                    }
                })
        };
        #[cfg(not(unix))]
        let result = child
            .lock()
            .map_err(|_| "task process lock failed".to_owned())?
            .kill()
            .map_err(|e| format!("cannot stop task: {e}"));
        if result.is_err() {
            if let Ok(mut state) = self.0.lock() {
                if let Some(run) = state.history.iter_mut().find(|run| run.id == run_id) {
                    run.status = "running".into();
                }
            }
        }
        result
    }

    pub fn send_key(&self, run_id: &str, key: &str) -> Result<(), String> {
        let input = self
            .0
            .lock()
            .map_err(|_| "task state is unavailable".to_owned())?
            .inputs
            .get(run_id)
            .cloned()
            .ok_or_else(|| "task run is not active".to_owned())?;
        let result = input
            .lock()
            .map_err(|_| "task input lock failed".to_owned())?
            .write_all(key.as_bytes())
            .map_err(|error| format!("cannot send task input: {error}"));
        result
    }

    pub fn restart(
        &self,
        run_id: &str,
        definition: TaskDefinition,
        root: PathBuf,
    ) -> Result<(), String> {
        let profile = self.0.lock().ok().and_then(|state| {
            state
                .history
                .iter()
                .find(|run| run.id == run_id)
                .and_then(|run| run.profile.clone())
        });
        self.restart_profile(run_id, definition, root, profile)
    }

    pub fn restart_profile(
        &self,
        run_id: &str,
        definition: TaskDefinition,
        root: PathBuf,
        profile_name: Option<String>,
    ) -> Result<(), String> {
        self.cancel(run_id)?;
        let runner = self.clone();
        let old_run_id = run_id.to_owned();
        thread::spawn(move || {
            loop {
                let active = runner
                    .0
                    .lock()
                    .ok()
                    .is_some_and(|state| state.children.contains_key(&old_run_id));
                if !active {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(50));
            }
            let _ = runner.start_profile(definition, &root, profile_name.as_deref());
        });
        Ok(())
    }

    fn append_output(&self, id: &str, chunk: &str) {
        if let Ok(mut state) = self.0.lock() {
            if let Some(run) = state.history.iter_mut().find(|run| run.id == id) {
                run.output.push_str(chunk);
                if run.output.len() > 256 * 1024 {
                    let mut keep_from = run.output.len() - 256 * 1024;
                    while !run.output.is_char_boundary(keep_from) {
                        keep_from += 1;
                    }
                    run.output.drain(..keep_from);
                }
            }
        }
    }

    fn finish(&self, id: &str, result: Result<std::process::ExitStatus, String>) {
        if let Ok(mut state) = self.0.lock() {
            state.children.remove(id);
            state.inputs.remove(id);
            if let Some(run) = state.history.iter_mut().find(|run| run.id == id) {
                let was_stopping = run.status == "stopping";
                run.finished_at_ms = Some(now_ms());
                run.exit_code = result
                    .as_ref()
                    .ok()
                    .and_then(std::process::ExitStatus::code);
                run.status = if was_stopping {
                    "stopped"
                } else {
                    match result {
                        Ok(s) if s.success() => "success",
                        Ok(_) => "failed",
                        Err(_) => "failed",
                    }
                }
                .into();
            }
            trim_history(&mut state);
        }
    }
}

fn spawn_reader<R: Read + Send + 'static>(stream: R, runner: TaskRunner, run_id: String) {
    thread::spawn(move || {
        let mut reader = stream;
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(length) => runner.append_output(
                    &run_id,
                    &String::from_utf8_lossy(
                        chunk.get(..length).map_or(&[] as &[u8], |bytes| bytes),
                    ),
                ),
            }
        }
    });
}

pub fn load(root: &Path) -> Result<Vec<TaskDefinition>, String> {
    let mut by_id = BTreeMap::new();
    for task in discover(root) {
        by_id.insert(task.id.clone(), task);
    }
    let path = root.join(".gsh").join("tasks.json");
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(by_id.into_values().collect())
        }
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    for task in parse(&content, root)? {
        by_id.insert(task.id.clone(), task);
    }
    Ok(by_id.into_values().collect())
}

pub fn parse(content: &str, root: &Path) -> Result<Vec<TaskDefinition>, String> {
    let json = strip_jsonc(content)?;
    let value: serde_json::Value =
        serde_json::from_str(&json).map_err(|e| format!("invalid tasks.json: {e}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "tasks.json must be an object".to_owned())?;
    let default_cwd = object.get("cwd").and_then(serde_json::Value::as_str);
    let entries = object
        .get("tasks")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "tasks.json must contain a tasks array".to_owned())?;
    let mut result = Vec::new();
    for item in entries {
        let Some(row) = item.as_object() else {
            continue;
        };
        if !visible_on_platform(row.get("platforms")) {
            continue;
        }
        let Some(label) = row
            .get("label")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            continue;
        };
        let Some(command) = row
            .get("command")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            continue;
        };
        let args = row
            .get("args")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .collect();
        let interactive_keys = row
            .get("interactiveKeys")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|key| {
                Some(InteractiveKey {
                    label: key.get("label")?.as_str()?.to_owned(),
                    key: key.get("key")?.as_str()?.to_owned(),
                })
            })
            .collect();
        let profiles = row
            .get("profiles")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|profile| {
                Some(TaskProfile {
                    name: profile.get("name")?.as_str()?.to_owned(),
                    args: profile
                        .get("args")
                        .and_then(serde_json::Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .collect(),
                })
            })
            .collect();
        let cwd = row
            .get("cwd")
            .and_then(serde_json::Value::as_str)
            .or(default_cwd)
            .map(|p| root.join(p).to_string_lossy().into_owned());
        result.push(TaskDefinition {
            id: format!("json:{label}"),
            label: label.to_owned(),
            command: command.to_owned(),
            args,
            cwd,
            interactive_keys,
            profiles,
        });
    }
    Ok(result)
}

fn visible_on_platform(platforms: Option<&serde_json::Value>) -> bool {
    let supported = match platforms {
        Some(serde_json::Value::String(platform)) => vec![platform.as_str()],
        Some(serde_json::Value::Array(platforms)) => platforms
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect(),
        _ => return true,
    };
    supported.is_empty()
        || supported
            .iter()
            .any(|platform| platform.eq_ignore_ascii_case(std::env::consts::OS))
}

pub(crate) fn strip_jsonc(input: &str) -> Result<String, String> {
    let input = gsh_core::strip_bom(input);
    let mut comments_removed = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let (mut string, mut escape) = (false, false);
    while let Some(ch) = chars.next() {
        if string {
            comments_removed.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                string = false;
            }
            continue;
        }
        if ch == '"' {
            string = true;
            comments_removed.push(ch);
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            chars.next();
            for c in chars.by_ref() {
                if c == '\n' {
                    comments_removed.push('\n');
                    break;
                }
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut closed = false;
            while let Some(c) = chars.next() {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    closed = true;
                    break;
                }
            }
            if !closed {
                return Err("unterminated comment in tasks.json".into());
            }
            continue;
        }
        comments_removed.push(ch);
    }
    let mut out = String::with_capacity(comments_removed.len());
    let mut chars = comments_removed.chars().peekable();
    let (mut string, mut escape) = (false, false);
    while let Some(ch) = chars.next() {
        if string {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                string = false;
            }
            continue;
        }
        if ch == '"' {
            string = true;
            out.push(ch);
            continue;
        }
        if ch == ',' {
            let mut look = chars.clone();
            while matches!(look.peek(), Some(' ' | '\n' | '\r' | '\t')) {
                look.next();
            }
            if matches!(look.peek(), Some('}' | ']')) {
                continue;
            }
        }
        out.push(ch);
    }
    Ok(out)
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

fn trim_history(state: &mut State) {
    while state.history.len() > HISTORY_LIMIT {
        let completed = state
            .history
            .iter()
            .rposition(|run| !state.children.contains_key(&run.id));
        let Some(index) = completed else { break };
        state.history.remove(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task_discovery::*;
    #[test]
    fn parses_flutter_tasks_jsonc_and_resolves_working_directory() {
        let root = tempfile::tempdir().expect("workspace");
        let tasks = parse(r#"{ // comment
          "cwd":"packages/app", "tasks":[{"label":"dev","command":"npm","args":["run","dev"], // trailing comma after comment
          },]
        }"#, root.path()).expect("valid fixture");
        assert_eq!(tasks.first().map(|t| t.id.as_str()), Some("json:dev"));
        assert_eq!(
            tasks.first().and_then(|t| t.cwd.as_deref()).map(Path::new),
            Some(root.path().join("packages").join("app").as_path())
        );
    }
    #[test]
    fn accepts_bom_at_the_start_of_tasks_jsonc() {
        let source = r#"{ "tasks": [{"label": "dev", "command": "npm"},] }"#;
        for prefix in ["", "\u{feff}"] {
            let tasks = parse(&format!("{prefix}{source}"), Path::new("/project")).unwrap();
            assert_eq!(tasks.first().map(|task| task.id.as_str()), Some("json:dev"));
        }
    }
    #[test]
    fn rejects_invalid_tasks_document() {
        assert!(parse("{\"tasks\":false}", Path::new("/p")).is_err());
    }

    #[test]
    fn discovers_npm_composer_make_and_cargo_tasks() {
        let root = tempfile::tempdir().expect("workspace");
        std::fs::write(
            root.path().join("package.json"),
            r#"{"scripts":{"dev":"vite","test":"vitest"}}"#,
        )
        .expect("package");
        std::fs::write(
            root.path().join("composer.json"),
            r#"{"scripts":{"lint":"phpcs"}}"#,
        )
        .expect("composer");
        std::fs::write(
            root.path().join("Cargo.toml"),
            "[package]\nname='fixture'\n",
        )
        .expect("cargo manifest");
        std::fs::write(root.path().join("Makefile"), ".PHONY: clean test\nclean:\n\trm -rf target\ntest: deps\n\ttrue\nreal-file:\n\ttouch real-file\n").expect("makefile");
        let discovered = discover(root.path());
        assert!(discovered.iter().any(|task| task.id == "npm:dev"));
        assert!(discovered.iter().any(|task| task.id == "composer:lint"));
        assert!(discovered.iter().any(|task| task.id == "cargo:test"));
        assert!(discovered.iter().any(|task| task.id == "make:clean"));
        assert!(!discovered.iter().any(|task| task.id == "make:real-file"));
    }

    #[test]
    fn compose_services_requires_a_valid_workspace_yaml_with_services() {
        let root = tempfile::tempdir().expect("workspace");
        let file = root.path().join("compose.yml");
        std::fs::write(
            &file,
            "services:\n  api:\n    image: test\n  db:\n    image: postgres\n",
        )
        .expect("compose file");
        let source = std::fs::read_to_string(&file).expect("compose source");
        let names = compose_services(&source, &file, root.path()).expect("services");
        assert_eq!(names, vec!["api".to_owned(), "db".to_owned()]);
        assert!(compose_services("services: []", &file, root.path()).is_none());
    }

    #[test]
    fn compose_tasks_include_service_profiles_and_relative_compose_file() {
        let root = Path::new("/workspace");
        let file = root.join("infra/compose.yaml");
        let tasks = compose_task_json(ComposeEngine::Docker, &file, root, &["api".into()]);
        assert_eq!(
            tasks
                .first()
                .and_then(|task| task.get("label"))
                .and_then(serde_json::Value::as_str),
            Some("api")
        );
        assert!(tasks
            .first()
            .and_then(|task| task.get("args"))
            .and_then(serde_json::Value::as_array)
            .is_some_and(|args| args.iter().any(|arg| arg.as_str() == Some("compose.yaml"))));
        assert_eq!(
            tasks
                .first()
                .and_then(|task| task.get("profiles"))
                .and_then(serde_json::Value::as_array)
                .map(Vec::len),
            Some(4)
        );
    }

    #[test]
    fn compose_merge_keeps_jsonc_comments_and_preserves_manual_conflicts() {
        let existing =
            "{\n  // user task\n  \"tasks\": [{\"label\":\"api\",\"command\":\"make\"}]\n}\n";
        let generated = vec![
            serde_json::json!({"label":"api","command":"docker","args":["compose"]}),
            serde_json::json!({"label":"db","command":"docker","args":["compose"]}),
        ];
        let (merged, conflicts) = merge_compose_tasks(existing, &generated).expect("merge");
        assert!(merged.contains("// user task"));
        assert!(merged.contains("\"label\":\"api\",\"command\":\"make\""));
        assert!(merged.contains("\"label\": \"db\""));
        assert_eq!(conflicts, vec!["api"]);
    }

    #[test]
    fn malformed_tasks_config_is_rejected_without_a_partial_merge() {
        assert!(merge_compose_tasks("{ invalid", &[serde_json::json!({"label":"api"})]).is_err());
    }

    #[test]
    fn compose_merge_adds_missing_tasks_array_without_reformatting_other_fields() {
        let (merged, conflicts) = merge_compose_tasks(
            "{\n  \"cwd\": \"packages/api\" // keep this comment\n}\n",
            &[serde_json::json!({"label":"api"})],
        )
        .expect("merge");
        assert!(merged.contains("\"cwd\": \"packages/api\""));
        assert!(merged.contains("// keep this comment"));
        assert!(merged.contains("\"tasks\": ["));
        assert!(conflicts.is_empty());
    }

    #[test]
    fn compose_merge_recognizes_existing_compose_task_and_stays_idempotent() {
        let existing = r#"{"tasks":[{"label":"api","command":"docker","args":["compose","-f","compose.yaml","up","-d","api"]}]}"#;
        let generated = [
            serde_json::json!({"label":"api","command":"docker","args":["compose","-f","compose.yaml","up","-d","api"]}),
        ];
        let (merged, conflicts) = merge_compose_tasks(existing, &generated).expect("merge");
        assert_eq!(merged, existing);
        assert!(conflicts.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn task_runner_streams_output_and_records_exit_status() {
        let root = tempfile::tempdir().expect("temporary workspace");
        let runner = TaskRunner::default();
        let id = runner
            .start(
                TaskDefinition {
                    id: "json:echo".into(),
                    label: "echo".into(),
                    command: "sh".into(),
                    args: vec!["-c".into(), "printf streamed".into()],
                    cwd: None,
                    interactive_keys: Vec::new(),
                    profiles: Vec::new(),
                },
                root.path(),
            )
            .expect("task starts");
        for _ in 0..100 {
            let finished = runner
                .history()
                .iter()
                .find(|run| run.id == id)
                .is_some_and(|run| run.finished_at_ms.is_some() && run.output.contains("streamed"));
            if finished {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let run = runner
            .history()
            .into_iter()
            .find(|run| run.id == id)
            .expect("run is retained");
        assert_eq!(run.status, "success");
        assert!(run.output.contains("streamed"));
    }

    #[cfg(unix)]
    #[test]
    fn task_runner_cancels_the_child_process_group() {
        let root = tempfile::tempdir().expect("temporary workspace");
        let runner = TaskRunner::default();
        let id = runner
            .start(
                TaskDefinition {
                    id: "json:sleep".into(),
                    label: "sleep".into(),
                    command: "sh".into(),
                    args: vec!["-c".into(), "sleep 10".into()],
                    cwd: None,
                    interactive_keys: Vec::new(),
                    profiles: Vec::new(),
                },
                root.path(),
            )
            .expect("task starts");
        runner.cancel(&id).expect("task stops");
        for _ in 0..100 {
            if runner
                .history()
                .iter()
                .find(|run| run.id == id)
                .is_some_and(|run| run.finished_at_ms.is_some())
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let run = runner
            .history()
            .into_iter()
            .find(|run| run.id == id)
            .expect("run is retained");
        assert_eq!(run.status, "stopped");
    }
}
