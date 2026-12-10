use std::collections::BTreeMap;

use iced::Task;
use serde_json::{json, Value};

use crate::{harness_monitor, labels, pane_id_for_term, term_id_from_pane_id, Msg, PaneTab, Shell};

fn owner<'a>(
    pid: u32,
    roots: &'a BTreeMap<u32, String>,
    parents: &BTreeMap<u32, u32>,
) -> Option<&'a str> {
    let mut next = pid;
    for _ in 0..=parents.len() {
        if let Some(id) = roots.get(&next) {
            return Some(id);
        }
        next = *parents.get(&next)?;
    }
    None
}

impl Shell {
    pub(crate) fn mcp_whoami(&self, command: gsh_ipc::PendingCommand) -> Task<Msg> {
        let pids = command
            .request
            .pointer("/args/pids")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .take(64)
            .filter_map(|pid| pid.as_u64().and_then(|pid| u32::try_from(pid).ok()))
            .collect::<Vec<_>>();
        let hint = command
            .request
            .get("tabId")
            .and_then(Value::as_str)
            .and_then(term_id_from_pane_id)
            .filter(|id| {
                self.terminals
                    .get(id)
                    .is_some_and(crate::TerminalPane::is_remote)
            })
            .map(pane_id_for_term);
        let identities: BTreeMap<_, _> = self
            .terminals
            .iter()
            .filter_map(|(&id, terminal)| {
                let model = self
                    .panes
                    .pane_of(&PaneTab::Terminal(id))
                    .and_then(|pane| self.panes.model(pane))?;
                let label = self
                    .terminal_labels
                    .get(&id)
                    .cloned()
                    .or_else(|| terminal.title())
                    .unwrap_or_else(|| model.display_title(&PaneTab::Terminal(id)));
                Some((pane_id_for_term(id), (terminal.child_pid(), label)))
            })
            .collect();
        let roots: BTreeMap<_, _> = identities
            .iter()
            .filter_map(|(id, (pid, _))| pid.map(|pid| (pid, id.clone())))
            .collect();
        let reply = command.reply;
        Task::perform(
            async move {
                let matched = match pids.as_slice() {
                    [pid] if !roots.is_empty() => {
                        let pid = *pid;
                        tokio::task::spawn_blocking(move || {
                            let root_pids = roots.keys().copied().collect::<Vec<_>>();
                            let parents = harness_monitor::scan(&root_pids)
                                .into_iter()
                                .map(|(pid, parent, ..)| (pid, parent))
                                .collect();
                            owner(pid, &roots, &parents).map(str::to_owned)
                        })
                        .await
                        .ok()
                        .flatten()
                    }
                    _ => pids.iter().find_map(|pid| roots.get(pid).cloned()),
                };
                matched
                    .or(hint)
                    .and_then(|id| identities.get(&id).map(|(_, label)| (id, label.clone())))
            },
            move |identity| {
                let response = match identity {
                    Some((id, label)) => json!({"ok":true,"data":{"tabId":id,"label":label}}),
                    None => json!({"ok":false,"error":labels::CLI_MCP_UNKNOWN_TERMINAL}),
                };
                let _ = reply.send(response);
                Msg::Noop
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_nearest_terminal_ancestor_and_rejects_unrelated_processes() {
        let roots = BTreeMap::from([(1, "t1".into()), (4, "t4".into())]);
        let parents = BTreeMap::from([(3, 1), (4, 3), (5, 4), (6, 7), (7, 6)]);
        assert_eq!(owner(5, &roots, &parents), Some("t4"));
        assert_eq!(owner(3, &roots, &parents), Some("t1"));
        assert_eq!(owner(6, &roots, &parents), None);
        assert_eq!(owner(99, &roots, &parents), None);
    }
}
