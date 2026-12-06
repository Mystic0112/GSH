//! Ponte interna entre o snapshot real da ilha e o protocolo móvel.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{mpsc, Mutex, OnceLock};

mod dispatch;
mod service;
pub(crate) use service::Service;

use gsh_mobile::{Agent, AgentState, ClientCommand, Event, MobileHub, Workspace};

struct Runtime {
    hub: MobileHub,
    commands: Mutex<mpsc::Receiver<ClientCommand>>,
    active_permissions: Mutex<BTreeSet<String>>,
    seen_chat_events: Mutex<BTreeSet<String>>,
    agent_states: Mutex<BTreeMap<String, AgentState>>,
}

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

fn runtime() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        let (hub, commands) = MobileHub::new();
        Runtime {
            hub,
            commands: Mutex::new(commands),
            active_permissions: Mutex::new(BTreeSet::new()),
            seen_chat_events: Mutex::new(BTreeSet::new()),
            agent_states: Mutex::new(BTreeMap::new()),
        }
    })
}

pub fn publish_chat_event(event: Event) {
    let runtime = runtime();
    let Ok(encoded) = serde_json::to_string(&event) else {
        return;
    };
    let Ok(mut seen) = runtime.seen_chat_events.lock() else {
        return;
    };
    if seen.insert(encoded) {
        while seen.len() > 512 {
            let Some(first) = seen.first().cloned() else {
                break;
            };
            seen.remove(&first);
        }
        runtime.hub.publish(event);
    }
}

pub fn hub() -> &'static MobileHub {
    &runtime().hub
}

pub fn publish_snapshot(snapshot: &gsh_ipc::IslandSnapshot) {
    let mut workspaces: BTreeMap<String, Workspace> = BTreeMap::new();
    let mut pending_ids = BTreeSet::new();
    for agent in &snapshot.agents {
        let workspace_id = if agent.workspace.is_empty() {
            "default"
        } else {
            agent.workspace.as_str()
        };
        let workspace = workspaces
            .entry(workspace_id.to_owned())
            .or_insert_with(|| Workspace {
                id: workspace_id.to_owned(),
                name: agent.workspace.clone(),
                agents: Vec::new(),
            });
        workspace.agents.push(Agent {
            id: agent.tab_id.clone(),
            name: agent.title.clone(),
            state: match agent.state.as_str() {
                "working" => AgentState::Working,
                "askingPermission" | "waiting" => AgentState::NeedsYou,
                _ => AgentState::Stopped,
            },
        });
        if let Some(ask) = &agent.ask {
            pending_ids.insert(ask.id.clone());
        }
    }
    let runtime = runtime();
    runtime.hub.publish(Event::Snapshot {
        workspaces: workspaces.into_values().collect(),
    });
    if let Ok(mut states) = runtime.agent_states.lock() {
        for agent in snapshot.agents.iter() {
            let next = match agent.state.as_str() {
                "working" => AgentState::Working,
                "askingPermission" | "waiting" => AgentState::NeedsYou,
                _ => AgentState::Stopped,
            };
            if matches!(
                states.get(&agent.tab_id),
                Some(AgentState::Working | AgentState::NeedsYou)
            ) && next == AgentState::Stopped
            {
                runtime.hub.publish(Event::TurnFinished {
                    agent_id: agent.tab_id.clone(),
                    result: String::new(),
                });
            }
            states.insert(agent.tab_id.clone(), next);
        }
        states.retain(|id, _| snapshot.agents.iter().any(|agent| &agent.tab_id == id));
    }
    if let Ok(mut active) = runtime.active_permissions.lock() {
        for agent in &snapshot.agents {
            let Some(ask) = &agent.ask else { continue };
            if active.insert(ask.id.clone()) {
                runtime.hub.publish(Event::Permission {
                    request: gsh_mobile::PermissionRequest {
                        request_id: ask.id.clone(),
                        agent_id: agent.tab_id.clone(),
                        tool: ask.tool_name.clone(),
                        input: ask.input.clone(),
                        description: Some(ask.input_summary.clone()),
                        always_rule: ask.always_rule.clone(),
                        options: if ask.always_rule.is_some() {
                            vec!["approve".into(), "deny".into(), "always_allow".into()]
                        } else {
                            vec!["approve".into(), "deny".into()]
                        },
                    },
                });
            }
        }
        let cleared = active.difference(&pending_ids).cloned().collect::<Vec<_>>();
        active.retain(|id| pending_ids.contains(id));
        for id in cleared {
            runtime.hub.clear_request(id);
        }
    }
}

pub fn take_commands() -> Vec<ClientCommand> {
    runtime()
        .commands
        .lock()
        .map(|receiver| receiver.try_iter().collect())
        .unwrap_or_default()
}
