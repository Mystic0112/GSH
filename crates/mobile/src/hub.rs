use std::collections::{BTreeMap, VecDeque};
use std::io::{BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, Weak};
use std::time::Duration;

use crate::{BrowserFrame, Command, Event, Frame, MobileMessage, PROTOCOL_VERSION};
use gsh_link::LinkStore;
use tokio::sync::Notify;

const DEFAULT_QUEUE_CAPACITY: usize = 32;
const MAX_FRAME_SUBSCRIPTIONS: usize = 4;
const MAX_TEXT_BYTES: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum HubError {
    #[error("device is not authorized")]
    Unauthorized,
    #[error("mobile command exceeds input limits")]
    InvalidCommand,
    #[error("mobile hub is closed")]
    Closed,
    #[error("mobile session is busy")]
    Busy,
    #[error("mobile stream failed: {0}")]
    Stream(String),
}

#[derive(Debug)]
struct Queue {
    events: VecDeque<Event>,
    closed: bool,
    frames: BTreeMap<String, Weak<()>>,
}

#[derive(Debug)]
struct Sink {
    queue: Mutex<Queue>,
    ready: Condvar,
    available: Notify,
    capacity: usize,
}

#[derive(Debug)]
struct Shared {
    sinks: Mutex<Vec<Weak<Sink>>>,
    commands: mpsc::SyncSender<ClientCommand>,
    capacity: usize,
    latest_snapshot: Mutex<Option<Event>>,
    pending_requests: Mutex<BTreeMap<String, Event>>,
}

/// Hub central do app. A camada de transporte autentica o peer e então chama
/// `connect`; o hub confirma o peer na lista de dispositivos pareados.
#[derive(Clone, Debug)]
pub struct MobileHub {
    shared: Arc<Shared>,
}

#[derive(Debug)]
pub struct Subscriber {
    sink: Arc<Sink>,
}

#[derive(Debug)]
pub struct Client {
    pub device_id: String,
    pub subscriber: Subscriber,
    commands: mpsc::SyncSender<ClientCommand>,
}

#[derive(Debug)]
pub struct ClientCommand {
    pub device_id: String,
    pub command: Command,
    source: Weak<Sink>,
    pub frames: Option<FrameSubscription>,
}

impl ClientCommand {
    pub fn is_connected(&self) -> bool {
        self.source
            .upgrade()
            .is_some_and(|sink| sink.queue.lock().is_ok_and(|queue| !queue.closed))
    }
}

/// Scoped to one agent and one connection. Replacing or removing the
/// subscription invalidates any capture worker that holds this handle.
#[derive(Debug)]
pub struct FrameSubscription {
    agent_id: String,
    sink: Weak<Sink>,
    generation: Arc<()>,
}

impl FrameSubscription {
    pub fn is_active(&self) -> bool {
        self.sink
            .upgrade()
            .is_some_and(|sink| sink.queue.lock().is_ok_and(|queue| self.matches(&queue)))
    }

    fn matches(&self, queue: &Queue) -> bool {
        !queue.closed
            && queue
                .frames
                .get(&self.agent_id)
                .is_some_and(|current| Weak::ptr_eq(current, &Arc::downgrade(&self.generation)))
    }

    pub fn publish(&self, mut frame: BrowserFrame) -> bool {
        let Some(sink) = self.sink.upgrade() else {
            return false;
        };
        let Ok(mut queue) = sink.queue.lock() else {
            return false;
        };
        if !self.matches(&queue) {
            return false;
        }
        frame.agent_id.clone_from(&self.agent_id);
        queue.remove_frames(&self.agent_id);
        sink.push(&mut queue, Event::BrowserFrame { frame });
        true
    }
}

impl Queue {
    fn remove_frames(&mut self, agent_id: &str) {
        self.events.retain(
            |event| !matches!(event, Event::BrowserFrame { frame } if frame.agent_id == agent_id),
        );
    }
}

impl Sink {
    fn push(&self, queue: &mut Queue, event: Event) {
        while queue.events.len() >= self.capacity {
            queue.events.pop_front();
        }
        queue.events.push_back(event);
        self.ready.notify_one();
        self.available.notify_one();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FramePacer {
    interval_ms: u64,
    last_sent_ms: Option<u64>,
}

impl FramePacer {
    pub fn new(max_fps: u8) -> Result<Self, HubError> {
        if !(1..=30).contains(&max_fps) {
            return Err(HubError::InvalidCommand);
        }
        Ok(Self {
            interval_ms: 1000_u64.div_ceil(u64::from(max_fps)),
            last_sent_ms: None,
        })
    }

    pub fn should_send(&mut self, now_ms: u64) -> bool {
        if self
            .last_sent_ms
            .is_none_or(|last| now_ms.saturating_sub(last) >= self.interval_ms)
        {
            self.last_sent_ms = Some(now_ms);
            true
        } else {
            false
        }
    }
}

impl MobileHub {
    pub fn new() -> (Self, mpsc::Receiver<ClientCommand>) {
        Self::with_capacity(DEFAULT_QUEUE_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> (Self, mpsc::Receiver<ClientCommand>) {
        let (commands, receiver) = mpsc::sync_channel(128);
        (
            Self {
                shared: Arc::new(Shared {
                    sinks: Mutex::new(Vec::new()),
                    commands,
                    capacity: capacity.max(1),
                    latest_snapshot: Mutex::new(None),
                    pending_requests: Mutex::new(BTreeMap::new()),
                }),
            },
            receiver,
        )
    }

    pub fn connect(
        &self,
        authenticated_device_id: &str,
        is_authorized: impl FnOnce(&str) -> bool,
    ) -> Result<Client, HubError> {
        if authenticated_device_id.trim().is_empty() || !is_authorized(authenticated_device_id) {
            return Err(HubError::Unauthorized);
        }
        let mut sinks = self.shared.sinks.lock().map_err(|_| HubError::Closed)?;
        let mut initial_events = self
            .shared
            .latest_snapshot
            .lock()
            .ok()
            .and_then(|snapshot| snapshot.clone())
            .into_iter()
            .collect::<VecDeque<_>>();
        if let Ok(pending) = self.shared.pending_requests.lock() {
            initial_events.extend(pending.values().cloned());
        }
        while initial_events.len() > self.shared.capacity {
            if initial_events.len() > 1 {
                initial_events.remove(1);
            } else {
                initial_events.pop_front();
            }
        }
        let sink = Arc::new(Sink {
            queue: Mutex::new(Queue {
                events: initial_events,
                closed: false,
                frames: BTreeMap::new(),
            }),
            ready: Condvar::new(),
            available: Notify::new(),
            capacity: self.shared.capacity,
        });
        sinks.retain(|sink| sink.strong_count() > 0);
        sinks.push(Arc::downgrade(&sink));
        Ok(Client {
            device_id: authenticated_device_id.to_owned(),
            subscriber: Subscriber { sink },
            commands: self.shared.commands.clone(),
        })
    }

    /// `authenticated_device_id` must come from the authenticated transport
    /// identity (for iroh, the remote node id), never from an unauthenticated
    /// client supplied label.
    pub fn connect_paired(
        &self,
        authenticated_device_id: &str,
        devices: &LinkStore,
    ) -> Result<Client, HubError> {
        let authorized = devices
            .is_authorized(authenticated_device_id)
            .unwrap_or(false);
        self.connect(authenticated_device_id, |_| authorized)
    }

    pub fn publish(&self, event: Event) {
        let Ok(mut sinks) = self.shared.sinks.lock() else {
            return;
        };
        if matches!(&event, Event::Snapshot { .. }) {
            if let Ok(mut latest) = self.shared.latest_snapshot.lock() {
                if latest.as_ref() == Some(&event) {
                    return;
                }
                *latest = Some(event.clone());
            }
        }
        match &event {
            Event::Permission { request } => {
                if let Ok(mut pending) = self.shared.pending_requests.lock() {
                    pending.insert(request.request_id.clone(), event.clone());
                }
            }
            Event::Question { request } => {
                if let Ok(mut pending) = self.shared.pending_requests.lock() {
                    pending.insert(request.request_id.clone(), event.clone());
                }
            }
            Event::Plan { request } => {
                if let Ok(mut pending) = self.shared.pending_requests.lock() {
                    pending.insert(request.request_id.clone(), event.clone());
                }
            }
            Event::RequestCleared { request_id } => {
                if let Ok(mut pending) = self.shared.pending_requests.lock() {
                    pending.remove(request_id);
                }
            }
            _ => {}
        }
        sinks.retain(|weak| {
            let Some(sink) = weak.upgrade() else {
                return false;
            };
            if let Ok(mut queue) = sink.queue.lock() {
                if !queue.closed {
                    sink.push(&mut queue, event.clone());
                }
            }
            true
        });
    }

    pub fn clear_request(&self, request_id: impl Into<String>) {
        self.publish(Event::RequestCleared {
            request_id: request_id.into(),
        });
    }

    pub fn close(&self) {
        let Ok(mut sinks) = self.shared.sinks.lock() else {
            return;
        };
        for weak in sinks.iter() {
            if let Some(sink) = weak.upgrade() {
                if let Ok(mut queue) = sink.queue.lock() {
                    queue.closed = true;
                    queue.frames.clear();
                    queue.events.clear();
                    sink.ready.notify_all();
                    sink.available.notify_one();
                }
            }
        }
        sinks.clear();
    }

    /// Bridges one already-authenticated full-duplex byte stream. The caller
    /// must derive the device ID from its transport's cryptographic identity.
    pub fn serve_stream<R, W>(
        &self,
        device_id: &str,
        authorized: impl FnOnce(&str) -> bool,
        reader: R,
        mut writer: W,
    ) -> Result<(), HubError>
    where
        R: Read + Send + 'static,
        W: Write,
    {
        let client = self.connect(device_id, authorized)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let reader_stop = stopped.clone();
        let command_client = client.clone_for_commands();
        let reader_thread = std::thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            while let Ok(Some(frame)) = crate::read_frame(&mut reader) {
                if command_client.receive(frame.message).is_err() {
                    break;
                }
            }
            reader_stop.store(true, Ordering::Release);
        });
        let mut write_error = None;
        let mut receive_error = None;
        loop {
            if stopped.load(Ordering::Acquire) {
                break;
            }
            match client.subscriber.recv_timeout(Duration::from_millis(100)) {
                Ok(Some(frame)) => {
                    if let Err(error) = crate::write_message(&mut writer, frame.message) {
                        write_error = Some(HubError::Stream(error.to_string()));
                        break;
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    receive_error = Some(error);
                    break;
                }
            }
        }
        stopped.store(true, Ordering::Release);
        drop(reader_thread);
        match write_error.or(receive_error) {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Client {
    pub fn send(&self, command: Command) -> Result<(), HubError> {
        validate_command(&command)?;
        let sink = &self.subscriber.sink;
        let mut queue = sink.queue.lock().map_err(|_| HubError::Closed)?;
        if queue.closed {
            return Err(HubError::Closed);
        }
        if let Command::UnsubscribeFrames { agent_id } = &command {
            queue.frames.remove(agent_id);
            queue.remove_frames(agent_id);
            return Ok(());
        }

        let subscription = if let Command::SubscribeFrames { agent_id, .. } = &command {
            queue
                .frames
                .retain(|_, generation| generation.strong_count() > 0);
            if queue.frames.len() >= MAX_FRAME_SUBSCRIPTIONS && !queue.frames.contains_key(agent_id)
            {
                return Err(HubError::Busy);
            }
            Some((agent_id.clone(), Arc::new(())))
        } else {
            None
        };
        let source = Arc::downgrade(sink);
        let frames = subscription
            .as_ref()
            .map(|(agent_id, generation)| FrameSubscription {
                agent_id: agent_id.clone(),
                sink: source.clone(),
                generation: generation.clone(),
            });
        self.commands
            .try_send(ClientCommand {
                device_id: self.device_id.clone(),
                command,
                source,
                frames,
            })
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => HubError::Busy,
                mpsc::TrySendError::Disconnected(_) => HubError::Closed,
            })?;
        if let Some((agent_id, generation)) = subscription {
            queue.remove_frames(&agent_id);
            queue.frames.insert(agent_id, Arc::downgrade(&generation));
        }
        Ok(())
    }

    pub(crate) fn receive(&self, message: MobileMessage) -> Result<(), HubError> {
        match message {
            MobileMessage::Command(Command::Ping { nonce }) if nonce.len() <= 128 => {
                self.subscriber.push(Event::Pong { nonce });
                Ok(())
            }
            MobileMessage::Command(Command::Ping { .. }) => Err(HubError::InvalidCommand),
            MobileMessage::Command(command) => self.send(command),
            MobileMessage::Event(_) => Err(HubError::InvalidCommand),
        }
    }

    fn clone_for_commands(&self) -> Self {
        Self {
            device_id: self.device_id.clone(),
            subscriber: Subscriber {
                sink: self.subscriber.sink.clone(),
            },
            commands: self.commands.clone(),
        }
    }
}

impl Subscriber {
    fn push(&self, event: Event) {
        if let Ok(mut queue) = self.sink.queue.lock() {
            if !queue.closed {
                self.sink.push(&mut queue, event);
            }
        }
    }

    pub(crate) async fn next_event(&self) -> Result<Event, HubError> {
        loop {
            {
                let mut queue = self.sink.queue.lock().map_err(|_| HubError::Closed)?;
                if queue.closed {
                    return Err(HubError::Closed);
                }
                if let Some(event) = queue.events.pop_front() {
                    return Ok(event);
                }
            }
            self.sink.available.notified().await;
        }
    }

    pub fn recv_timeout(&self, timeout: Duration) -> Result<Option<Frame>, HubError> {
        let queue = self.sink.queue.lock().map_err(|_| HubError::Closed)?;
        let (mut queue, _) = self
            .sink
            .ready
            .wait_timeout_while(queue, timeout, |queue| {
                queue.events.is_empty() && !queue.closed
            })
            .map_err(|_| HubError::Closed)?;
        if let Some(event) = queue.events.pop_front() {
            return Ok(Some(Frame {
                version: PROTOCOL_VERSION,
                message: MobileMessage::Event(event),
            }));
        }
        if queue.closed {
            Err(HubError::Closed)
        } else {
            Ok(None)
        }
    }
}

fn validate_command(command: &Command) -> Result<(), HubError> {
    let valid_id = |id: &str| !id.is_empty() && id.len() <= 128;
    let valid = match command {
        Command::ChatMessage { agent_id, text } | Command::TerminalInput { agent_id, text, .. } => {
            valid_id(agent_id) && text.len() <= MAX_TEXT_BYTES
        }
        Command::AnswerQuestion { request_id, answer } => {
            valid_id(request_id) && answer.to_string().len() <= MAX_TEXT_BYTES
        }
        Command::PlanDecision {
            request_id,
            decision: crate::protocol::PlanDecision::Adjust { text },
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
    };
    if valid {
        Ok(())
    } else {
        Err(HubError::InvalidCommand)
    }
}

#[cfg(test)]
mod tests;
