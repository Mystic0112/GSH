use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard, Weak},
};

use gsh_mobile::{Command, PermissionDecision};
use tokio::sync::{mpsc, watch};

use crate::{ClientError, ConnectionState, Event, Failure, PendingRequest, StateSnapshot};

pub(crate) const COMMAND_CAPACITY: usize = 32;
const EVENT_CAPACITY: usize = 32;
const MESSAGE_HISTORY: usize = 10;
const MAX_FRAME_SUBSCRIPTIONS: usize = 4;

#[uniffi::export(with_foreign)]
pub trait StateListener: Send + Sync {
    fn on_state(&self, snapshot: StateSnapshot);
    fn on_event(&self, event: Event);
}

#[derive(Default)]
struct View {
    snapshot: StateSnapshot,
    commands: Option<mpsc::Sender<Command>>,
    subscriptions: BTreeMap<String, (u8, u8)>,
    frame_revisions: HashMap<String, u64>,
    revision: u64,
    epoch: u64,
}

pub(crate) struct Shared {
    view: Mutex<View>,
    changed: watch::Sender<()>,
    events: mpsc::Sender<(u64, Event)>,
}

pub(crate) struct Observations {
    changed: watch::Receiver<()>,
    events: mpsc::Receiver<(u64, Event)>,
}

impl Shared {
    pub(crate) fn new() -> (Arc<Self>, Observations) {
        let (changed, changes) = watch::channel(());
        let (events, received) = mpsc::channel(EVENT_CAPACITY);
        let shared = Self {
            view: Mutex::new(View::default()),
            changed,
            events,
        };
        (
            Arc::new(shared),
            Observations {
                changed: changes,
                events: received,
            },
        )
    }

    fn view(&self) -> MutexGuard<'_, View> {
        self.view
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn snapshot(&self) -> StateSnapshot {
        self.view().snapshot.clone()
    }

    pub(crate) fn transition(&self, connection: ConnectionState, failure: Option<Failure>) {
        let mut view = self.view();
        view.commands = None;
        view.epoch = view.epoch.wrapping_add(1);
        view.snapshot = StateSnapshot {
            connection,
            last_failure: failure,
            ..StateSnapshot::default()
        };
        view.frame_revisions.clear();
        if matches!(
            connection,
            ConnectionState::Disconnected | ConnectionState::Unauthorized
        ) {
            view.subscriptions.clear();
        }
        self.changed.send_replace(());
        if let Some(reason) = failure {
            // The snapshot remains authoritative if the observer is busy.
            let _ = self.events.try_send((view.epoch, Event::Failed { reason }));
        }
    }

    pub(crate) fn connected(&self) -> (mpsc::Receiver<Command>, Vec<Command>) {
        let (send, recv) = mpsc::channel(COMMAND_CAPACITY);
        let mut view = self.view();
        view.commands = Some(send);
        view.snapshot.connection = ConnectionState::Connected;
        view.snapshot.last_failure = None;
        let restore = view
            .subscriptions
            .iter()
            .map(|(agent_id, &(max_fps, quality))| Command::SubscribeFrames {
                agent_id: agent_id.clone(),
                max_fps,
                quality,
            })
            .collect();
        self.changed.send_replace(());
        (recv, restore)
    }

    pub(crate) fn enqueue(&self, command: Command) -> Result<(), ClientError> {
        if !is_valid_command(&command) {
            return Err(ClientError::InvalidCommand);
        }

        let mut view = self.view();
        let queue = view.commands.as_ref().ok_or(ClientError::NotConnected)?;
        if !view.request_allows(&command) {
            return Err(ClientError::RequestUnavailable);
        }
        if let Command::SubscribeFrames {
            agent_id,
            max_fps,
            quality,
        } = &command
        {
            if view.subscriptions.get(agent_id) == Some(&(*max_fps, *quality)) {
                return Ok(());
            }
            if view.subscriptions.len() >= MAX_FRAME_SUBSCRIPTIONS
                && !view.subscriptions.contains_key(agent_id)
            {
                return Err(ClientError::TooManySubscriptions);
            }
        }
        // Reserve capacity before moving the command or changing local intent.
        let permit = queue.clone().try_reserve_owned().map_err(queue_error)?;
        let changed = match &command {
            Command::SubscribeFrames {
                agent_id,
                max_fps,
                quality,
            } => {
                view.subscriptions
                    .insert(agent_id.clone(), (*max_fps, *quality));
                view.remove_frame(agent_id)
            }
            Command::UnsubscribeFrames { agent_id } => {
                view.subscriptions.remove(agent_id);
                view.remove_frame(agent_id)
            }
            _ => false,
        };
        permit.send(command);
        if changed {
            self.changed.send_replace(());
        }
        Ok(())
    }

    pub(crate) fn apply(&self, event: Event) {
        let mut view = self.view();
        let changed = match &event {
            Event::Snapshot { workspaces } => {
                view.snapshot.workspaces.clone_from(workspaces);
                view.prune_removed_agents();
                true
            }
            Event::Request { request } => {
                view.snapshot
                    .pending_requests
                    .insert(request.request_id().to_owned(), request.clone());
                true
            }
            Event::RequestCleared { request_id } => {
                view.snapshot.pending_requests.remove(request_id).is_some()
            }
            Event::AgentMessage { message } => {
                let history = view
                    .snapshot
                    .latest_messages
                    .entry(message.agent_id.clone())
                    .or_default();
                if history.len() == MESSAGE_HISTORY {
                    history.remove(0);
                }
                history.push(message.clone());
                true
            }
            Event::BrowserFrame { frame } => {
                if view.subscriptions.contains_key(&frame.agent_id) {
                    view.revision = view.revision.wrapping_add(1);
                    let revision = view.revision;
                    view.frame_revisions
                        .insert(frame.agent_id.clone(), revision);
                    view.snapshot
                        .frames
                        .insert(frame.agent_id.clone(), frame.clone());
                    self.changed.send_replace(());
                }
                // Frames are delivered from the latest snapshot, outside the event queue.
                return;
            }
            _ => false,
        };
        if changed {
            self.changed.send_replace(());
        }
        // Transient events are best effort. Pending requests and messages also live in state.
        let _ = self.events.try_send((view.epoch, event));
    }
}

impl View {
    fn remove_frame(&mut self, agent_id: &str) -> bool {
        self.frame_revisions.remove(agent_id);
        self.snapshot.frames.remove(agent_id).is_some()
    }

    fn prune_removed_agents(&mut self) {
        let agents = self
            .snapshot
            .workspaces
            .iter()
            .flat_map(|ws| &ws.agents)
            .map(|agent| agent.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        self.snapshot
            .latest_messages
            .retain(|id, _| agents.contains(id.as_str()));
        self.snapshot
            .frames
            .retain(|id, _| agents.contains(id.as_str()));
        self.frame_revisions
            .retain(|id, _| agents.contains(id.as_str()));
    }

    fn request_allows(&self, command: &Command) -> bool {
        match command {
            Command::PermissionDecision {
                request_id,
                decision,
            } => {
                let option = match decision {
                    PermissionDecision::Approve => "approve",
                    PermissionDecision::Deny => "deny",
                    PermissionDecision::AlwaysAllow => "always_allow",
                };
                matches!(self.snapshot.pending_requests.get(request_id),
                    Some(PendingRequest::Permission { options, .. }) if options.iter().any(|item| item == option))
            }
            Command::AnswerQuestion { request_id, .. } => {
                matches!(
                    self.snapshot.pending_requests.get(request_id),
                    Some(PendingRequest::Question { .. })
                )
            }
            Command::PlanDecision {
                request_id,
                decision,
            } => {
                let option = match decision {
                    gsh_mobile::PlanDecision::Approve => "approve",
                    gsh_mobile::PlanDecision::Adjust { .. } => "adjust",
                };
                matches!(self.snapshot.pending_requests.get(request_id),
                    Some(PendingRequest::Plan { options, .. }) if options.iter().any(|item| item == option))
            }
            _ => true,
        }
    }
}

pub(crate) fn is_valid_command(command: &Command) -> bool {
    const MAX_TEXT_BYTES: usize = 64 * 1024;
    let valid_id = |id: &str| !id.is_empty() && id.len() <= 128;
    match command {
        Command::ChatMessage { agent_id, text } | Command::TerminalInput { agent_id, text, .. } => {
            valid_id(agent_id) && text.len() <= MAX_TEXT_BYTES
        }
        Command::AnswerQuestion { request_id, answer } => {
            valid_id(request_id) && answer.to_string().len() <= MAX_TEXT_BYTES
        }
        Command::PlanDecision {
            request_id,
            decision: gsh_mobile::PlanDecision::Adjust { text },
        } => valid_id(request_id) && text.len() <= MAX_TEXT_BYTES,
        Command::PlanDecision { request_id, .. }
        | Command::PermissionDecision { request_id, .. } => valid_id(request_id),
        Command::SubscribeFrames {
            agent_id,
            max_fps,
            quality,
        } => valid_id(agent_id) && (1..=30).contains(max_fps) && (1..=100).contains(quality),
        Command::UnsubscribeFrames { agent_id } => valid_id(agent_id),
        Command::Ping { nonce } => nonce.len() <= 128,
    }
}

pub(crate) fn queue_error<T>(error: mpsc::error::TrySendError<T>) -> ClientError {
    match error {
        mpsc::error::TrySendError::Full(_) => ClientError::QueueFull,
        mpsc::error::TrySendError::Closed(_) => ClientError::NotConnected,
    }
}

impl Observations {
    pub(crate) async fn run(mut self, shared: Weak<Shared>, listener: Arc<dyn StateListener>) {
        let mut delivered = HashMap::new();
        self.changed.mark_changed();
        loop {
            tokio::select! {
                update = self.changed.changed() => {
                    if update.is_err() {
                        break;
                    }
                    let Some(shared) = shared.upgrade() else { break };
                    let (snapshot, revisions, epoch) = {
                        let view = shared.view();
                        (view.snapshot.clone(), view.frame_revisions.clone(), view.epoch)
                    };
                    let frames = revisions.iter().filter_map(|(id, revision)| {
                        if delivered.get(id) == Some(revision) {
                            return None;
                        }
                        snapshot.frames.get(id).cloned()
                    }).collect::<Vec<_>>();
                    delivered = revisions;
                    listener.on_state(snapshot);
                    if epoch == shared.view().epoch {
                        for frame in frames {
                            listener.on_event(Event::BrowserFrame { frame });
                        }
                    }
                }
                event = self.events.recv() => {
                    let Some((epoch, event)) = event else { break };
                    let Some(shared) = shared.upgrade() else { break };
                    if epoch == shared.view().epoch {
                        listener.on_event(event);
                    }
                }
            }
        }
    }
}
