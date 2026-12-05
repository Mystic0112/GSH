//! Aplicação de layouts .ckp pelo editor e pela CLI.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gsh_config::ckp::{self, CkpLayout, CkpPane, CkpSplit};
use iced::widget::pane_grid::Axis;
use iced::Task;
use serde_json::json;

use crate::{graph_chat_id, labels, term_id_from_pane_id, Msg, PaneTab, Shell, TermId};

struct Step {
    pane: CkpPane,
    split: Option<Axis>,
    skip: bool,
}

fn layout_steps(panes: Vec<CkpPane>, mut taken: BTreeSet<String>) -> Vec<Step> {
    let mut previous_created = false;
    panes
        .into_iter()
        .map(|pane| {
            let skip = !taken.insert(pane.name.to_lowercase());
            let split = match (previous_created && !skip, &pane.split) {
                (true, CkpSplit::Right) => Some(Axis::Vertical),
                (true, CkpSplit::Down) => Some(Axis::Horizontal),
                _ => None,
            };
            previous_created = !skip;
            Step { pane, split, skip }
        })
        .collect()
}

#[derive(Default)]
struct Report {
    created: Vec<String>,
    skipped: Vec<String>,
}

fn tabs_to_close(tabs: &[PaneTab], keep: Option<&PaneTab>) -> Vec<usize> {
    tabs.iter()
        .enumerate()
        .filter_map(|(index, tab)| (Some(tab) != keep).then_some(index))
        .collect()
}

impl Shell {
    pub(crate) fn orchestrate(&mut self, command: gsh_ipc::PendingCommand) -> Task<Msg> {
        let request = &command.request;
        let result = request
            .pointer("/args/path")
            .and_then(serde_json::Value::as_str)
            .filter(|path| !path.trim().is_empty())
            .map(Path::new)
            .ok_or_else(|| labels::CLI_LAYOUT_MISSING_PATH.to_owned())
            .and_then(|path| {
                if !path.is_absolute() {
                    return Err(labels::CLI_LAYOUT_ABSOLUTE_PATH.to_owned());
                }
                let base = path.parent().ok_or(labels::CLI_LAYOUT_ABSOLUTE_PATH)?;
                let spec = ckp::load(path).map_err(|error| error.to_string())?;
                Ok((base, spec))
            });

        let mut task = Task::none();
        let response = match result {
            Err(error) => json!({"ok":false,"error":error}),
            Ok((base, spec)) => {
                let caller = request
                    .get("tabId")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|id| {
                        term_id_from_pane_id(id)
                            .map(PaneTab::Terminal)
                            .or_else(|| graph_chat_id(id).map(PaneTab::Chat))
                            .or_else(|| {
                                id.strip_prefix("f:").map(|path| PaneTab::File(path.into()))
                            })
                    });
                let caller = caller.filter(|tab| self.panes.pane_of(tab).is_some());
                let append = request
                    .pointer("/args/append")
                    .and_then(serde_json::Value::as_bool)
                    == Some(true);
                let closed = if append {
                    0
                } else {
                    self.close_tabs_for_layout(caller.as_ref())
                };
                let steps = self.layout_steps(spec);
                let (result, apply_task) = self.apply_layout_steps(base, steps);
                task = apply_task;
                match result {
                    Ok(report) => json!({"ok":true,"data":{
                        "created":report.created,"skipped":report.skipped,"closed":closed
                    }}),
                    Err(error) => json!({"ok":false,"error":error}),
                }
            }
        };
        let _ = command.reply.send(response);
        task
    }

    fn close_tabs_for_layout(&mut self, keep: Option<&PaneTab>) -> usize {
        if let Some(pane) = keep.and_then(|tab| self.panes.pane_of(tab)) {
            self.panes.focus(pane);
        }
        let mut removed = Vec::new();
        for pane in self.panes.leaves() {
            if let Some(model) = self.panes.model_mut(pane) {
                let indices = tabs_to_close(model.tabs(), keep);
                removed.extend(model.close_many(&indices));
            }
            // Keep the caller's leaf, or a single empty leaf if there is no caller.
            self.panes.close_if_empty(pane);
        }
        if !removed.is_empty() {
            self.pending_close_pane = None;
            self.pending_close_tabs = None;
            self.pending_close_file = None;
            self.pending_close_query = None;
            self.tab_list_open = None;
            self.tab_menu = None;
            self.tab_rename = None;
            self.hovered_tab = None;
        }
        let closed = removed.len();
        for tab in removed {
            self.dispose_tab(tab);
        }
        closed
    }

    pub(crate) fn apply_ckp_editor(&mut self, path: &Path) -> Task<Msg> {
        let Some(editor) = self.editors.get(path) else {
            return Task::none();
        };
        let result = ckp::parse(path, editor.state.buffer.text())
            .map_err(|error| error.to_string())
            .and_then(|spec| {
                let base = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .or_else(|| self.active_workspace_dir())
                    .ok_or(labels::CLI_LAYOUT_NO_WORKSPACE)?
                    .to_path_buf();
                let steps = self.layout_steps(spec);
                for step in steps.iter().filter(|step| !step.skip) {
                    pane_cwd(&base, &step.pane)?;
                }
                Ok((base, steps))
            });
        let (error, task) = match result {
            Ok((base, steps)) => {
                let (result, task) = self.apply_layout_steps(&base, steps);
                (result.err(), task)
            }
            Err(error) => (Some(error), Task::none()),
        };
        if let Some(editor) = self.editors.get_mut(path) {
            editor.ckp_error = error;
        }
        task
    }

    fn layout_steps(&self, spec: CkpLayout) -> Vec<Step> {
        let mut taken = BTreeSet::new();
        for model in self.panes.models() {
            for tab in model.tabs() {
                let title = if let PaneTab::Terminal(id) = tab {
                    model
                        .terminal_label(*id)
                        .map(str::to_owned)
                        .or_else(|| self.terminal_labels.get(id).cloned())
                        .or_else(|| self.terminals.get(id).and_then(crate::TerminalPane::title))
                        .unwrap_or_else(|| tab.title())
                } else {
                    model.display_title(tab)
                };
                taken.insert(title.to_lowercase());
            }
        }
        layout_steps(spec.panes, taken)
    }

    fn apply_layout_steps(
        &mut self,
        base: &Path,
        steps: Vec<Step>,
    ) -> (Result<Report, String>, Task<Msg>) {
        let mut report = Report::default();
        let mut tasks = Vec::new();
        let result = (|| {
            for step in steps {
                let pane = step.pane;
                if step.skip {
                    report.skipped.push(pane.name);
                    continue;
                }
                let cwd = pane_cwd(base, &pane)?;
                let anchor = self.panes.focused();
                let target = step
                    .split
                    .and_then(|axis| self.panes.split_empty(anchor, axis))
                    .unwrap_or(anchor);
                let id = self.panes.alloc_term_id();
                let model = self
                    .panes
                    .model_mut(target)
                    .ok_or(labels::CLI_LAYOUT_NO_WORKSPACE)?;
                model.open_terminal(id);
                model.set_terminal_label(id, pane.name.clone());
                self.terminal_labels.insert(id, pane.name.clone());
                let terminal = self.spawn_terminal_for_dir(id, Some(&cwd));
                if let Some(workspace) = self.workspaces.active() {
                    if let Some(context) = self.terminal_contexts.get_mut(&id) {
                        context.workspace = Some(workspace.reference());
                        context.channel = workspace.channel_id().cloned();
                    }
                }
                if let (Some(pid), Some(command)) = (
                    terminal.child_pid(),
                    pane.command.filter(|command| !command.is_empty()),
                ) {
                    tasks.push(Task::perform(
                        async move {
                            tokio::time::sleep(Duration::from_millis(700)).await;
                            command
                        },
                        move |command| Msg::LayoutStartupCommand(id, pid, command),
                    ));
                }
                self.terminals.insert(id, terminal);
                report.created.push(pane.name);
            }
            Ok(report)
        })();
        self.layout_save_due = Some(Instant::now() + Duration::from_millis(500));
        tasks.push(self.reveal_focused_active_tab());
        (result, Task::batch(tasks))
    }

    pub(crate) fn run_layout_startup_command(&mut self, id: TermId, pid: u32, command: &str) {
        if let Some(terminal) = self
            .terminals
            .get_mut(&id)
            .filter(|term| term.child_pid() == Some(pid))
        {
            let _ = terminal.send_text(&format!("{command}\r"));
        }
    }
}

fn pane_cwd(base: &Path, pane: &CkpPane) -> Result<PathBuf, String> {
    let mut relative = pane.cwd.as_path();
    while let Ok(rest) = relative.strip_prefix(".") {
        relative = rest;
    }
    let cwd = if relative.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(relative)
    };
    if cwd.is_dir() {
        Ok(cwd)
    } else {
        Err(labels::cli_layout_missing_directory(&pane.name, &pane.cwd))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(shell: &mut Shell, path: &Path, append: bool) -> serde_json::Value {
        let (reply, result) = std::sync::mpsc::sync_channel(1);
        let _ = shell.handle_team_cli(gsh_ipc::PendingCommand {
            request: json!({"cmd":"orchestrate","tabId":"t1","args":{"path":path,"append":append}}),
            reply,
        });
        result.try_recv().unwrap()
    }

    #[test]
    fn invalid_layout_leaves_all_tabs_open_and_default_keeps_the_caller() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dev.ckp");
        let mut shell = crate::tests::test_shell();
        let original_pane = shell.panes.focused();
        shell
            .panes
            .focused_model_mut()
            .set_terminal_label(1, "Caller".into());
        let _ = shell.update(Msg::SplitPane(original_pane, Axis::Horizontal));
        let _ = shell.update(Msg::NewTerminalTab);
        let before = shell.panes.snapshot();

        std::fs::write(&path, "panes: []").unwrap();
        assert_eq!(run(&mut shell, &path, false).get("ok"), Some(&json!(false)));
        assert_eq!(shell.panes.snapshot(), before);
        assert_eq!(shell.terminals.len(), 3);

        std::fs::write(
            &path,
            "panes:\n  - name: Build\n  - name: Logs\n    split: right\n",
        )
        .unwrap();
        let response = run(&mut shell, &path, false);
        assert_eq!(
            response,
            json!({"ok":true,"data":{"created":["Build","Logs"],"skipped":[],"closed":2}})
        );
        assert_eq!(shell.panes.leaves().len(), 2);
        assert!(shell.terminals.contains_key(&1));
        assert!(!shell.terminals.contains_key(&2));
        assert!(!shell.terminals.contains_key(&3));
        assert!(shell.editors.is_empty());
        let appended = run(&mut shell, &path, true);
        assert_eq!(
            appended,
            json!({"ok":true,"data":{"created":[],"skipped":["Build","Logs"],"closed":0}})
        );
        assert_eq!(shell.terminals.len(), 3);
    }

    #[test]
    fn skipped_label_breaks_split_anchor_and_preserves_report_order() {
        let spec = ckp::parse(Path::new("dev.ckp"), "panes:\n  - name: Build\n  - name: SHELL\n    split: right\n  - name: Logs\n    split: down\n  - name: Watch\n    split: right\n").unwrap();
        let steps = layout_steps(spec.panes, BTreeSet::from(["shell".to_owned()]));
        assert_eq!(
            steps
                .iter()
                .map(|step| (step.pane.name.as_str(), step.skip, step.split))
                .collect::<Vec<_>>(),
            [
                ("Build", false, None),
                ("SHELL", true, None),
                ("Logs", false, None),
                ("Watch", false, Some(Axis::Vertical)),
            ]
        );
    }

    #[test]
    fn replacement_keeps_only_the_caller_even_when_other_tabs_have_labels() {
        let tabs = [
            PaneTab::Terminal(7),
            PaneTab::Terminal(2),
            PaneTab::File("dev.ckp".into()),
        ];
        assert_eq!(tabs_to_close(&tabs, Some(&PaneTab::Terminal(2))), [0, 2]);
        assert_eq!(tabs_to_close(&tabs, None), [0, 1, 2]);
    }
}
