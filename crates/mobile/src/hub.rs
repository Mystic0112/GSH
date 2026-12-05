use std::collections::{BTreeMap, VecDeque};
use std::io::{BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, Weak};
use std::time::Duration;

use crate::{Command, Event, Frame, MobileMessage, PROTOCOL_VERSION};
use gsh_link::LinkStore;

const DEFAULT_QUEUE_CAPACITY: usize = 32;
const MAX_TEXT_BYTES: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum HubError {
    #[error("device is not authorized")]
    Unauthorized,
    #[error("mobile command exceeds input limits")]
    InvalidCommand,
    #[error("mobile hub is closed")]
    Closed,
    #[error("mobile stream failed: {0}")]
    Stream(String),
}

#[derive(Debug)]
struct Queue {
    events: VecDeque<Event>,
    closed: bool,
}

#[derive(Debug)]
struct Sink {
    queue: Mutex<Queue>,
    ready: Condvar,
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

#[derive(Debug, Clone, PartialEq)]
pub struct ClientCommand {
    pub device_id: String,
    pub command: Command,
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
        Ok(Self { interval_ms: 1000_u64.div_ceil(u64::from(max_fps)), last_sent_ms: None })
    }

    pub fn should_send(&mut self, now_ms: u64) -> bool {
        if self.last_sent_ms.is_none_or(|last| now_ms.saturating_sub(last) >= self.interval_ms) {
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
        let mut initial_events = self.shared.latest_snapshot.lock().ok().and_then(|snapshot| snapshot.clone()).into_iter().collect::<VecDeque<_>>();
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
            queue: Mutex::new(Queue { events: initial_events, closed: false }),
            ready: Condvar::new(),
            capacity: self.shared.capacity,
        });
        if let Ok(mut sinks) = self.shared.sinks.lock() {
            sinks.retain(|sink| sink.strong_count() > 0);
            sinks.push(Arc::downgrade(&sink));
        } else {
            return Err(HubError::Closed);
        }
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
        if matches!(&event, Event::Snapshot { .. }) {
            if let Ok(mut latest) = self.shared.latest_snapshot.lock() {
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
        let Ok(mut sinks) = self.shared.sinks.lock() else { return };
        sinks.retain(|weak| {
            let Some(sink) = weak.upgrade() else { return false };
            if let Ok(mut queue) = sink.queue.lock() {
                if !queue.closed {
                    while queue.events.len() >= sink.capacity.max(1) {
                        queue.events.pop_front();
                    }
                    queue.events.push_back(event.clone());
                    sink.ready.notify_one();
                }
            }
            true
        });
    }

    pub fn clear_request(&self, request_id: impl Into<String>) {
        self.publish(Event::RequestCleared { request_id: request_id.into() });
    }

    pub fn close(&self) {
        let Ok(mut sinks) = self.shared.sinks.lock() else { return };
        for weak in sinks.iter() {
            if let Some(sink) = weak.upgrade() {
                if let Ok(mut queue) = sink.queue.lock() {
                    queue.closed = true;
                    sink.ready.notify_all();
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
            loop {
                match crate::read_frame(&mut reader) {
                    Ok(Some(frame)) => match frame.message {
                        MobileMessage::Command(Command::Ping { nonce }) => {
                            command_client.subscriber.push(Event::Pong { nonce });
                        }
                        MobileMessage::Command(command) => {
                            if command_client.send(command).is_err() { break; }
                        }
                        MobileMessage::Event(_) => break,
                    },
                    Ok(None) | Err(_) => break,
                }
            }
            reader_stop.store(true, Ordering::Release);
        });
        let mut write_error = None;
        let mut receive_error = None;
        loop {
            if stopped.load(Ordering::Acquire) { break; }
            match client.subscriber.recv_timeout(Duration::from_millis(100)) {
                Ok(Some(frame)) => {
                    if let Err(error) = crate::write_message(&mut writer, frame.message) {
                        write_error = Some(HubError::Stream(error.to_string()));
                        break;
                    }
                }
                Ok(None) => {},
                Err(error) => {
                    receive_error = Some(error);
                    break;
                }
            }
        }
        stopped.store(true, Ordering::Release);
        drop(reader_thread);
        match write_error.or(receive_error) { Some(error) => Err(error), None => Ok(()) }
    }
}

impl Client {
    pub fn send(&self, command: Command) -> Result<(), HubError> {
        validate_command(&command)?;
        self.commands
            .send(ClientCommand { device_id: self.device_id.clone(), command })
            .map_err(|_| HubError::Closed)
    }

    fn clone_for_commands(&self) -> Self {
        Self {
            device_id: self.device_id.clone(),
            subscriber: Subscriber { sink: self.subscriber.sink.clone() },
            commands: self.commands.clone(),
        }
    }
}

impl Subscriber {
    fn push(&self, event: Event) {
        if let Ok(mut queue) = self.sink.queue.lock() {
            if !queue.closed {
                while queue.events.len() >= self.sink.capacity.max(1) {
                    queue.events.pop_front();
                }
                queue.events.push_back(event);
                self.sink.ready.notify_one();
            }
        }
    }

    pub fn recv_timeout(&self, timeout: Duration) -> Result<Option<Frame>, HubError> {
        let queue = self.sink.queue.lock().map_err(|_| HubError::Closed)?;
        let (mut queue, _) = self
            .sink
            .ready
            .wait_timeout_while(queue, timeout, |queue| queue.events.is_empty() && !queue.closed)
            .map_err(|_| HubError::Closed)?;
        if let Some(event) = queue.events.pop_front() {
            return Ok(Some(Frame { version: PROTOCOL_VERSION, message: MobileMessage::Event(event) }));
        }
        if queue.closed { Err(HubError::Closed) } else { Ok(None) }
    }
}

fn validate_command(command: &Command) -> Result<(), HubError> {
    let valid = match command {
        Command::ChatMessage { agent_id, text } => !agent_id.is_empty() && text.len() <= MAX_TEXT_BYTES,
        Command::TerminalInput { agent_id, text, .. } => !agent_id.is_empty() && text.len() <= MAX_TEXT_BYTES,
        Command::AnswerQuestion { request_id, answer } => !request_id.is_empty() && answer.to_string().len() <= MAX_TEXT_BYTES,
        Command::PlanDecision { request_id, decision: crate::protocol::PlanDecision::Adjust { text } } => !request_id.is_empty() && text.len() <= MAX_TEXT_BYTES,
        Command::PlanDecision { request_id, .. } | Command::PermissionDecision { request_id, .. } => !request_id.is_empty(),
        Command::SubscribeFrames { agent_id, max_fps, quality } => !agent_id.is_empty() && *max_fps <= 30 && (1..=100).contains(quality),
        Command::UnsubscribeFrames { agent_id } => !agent_id.is_empty(),
        Command::Ping { nonce } => nonce.len() <= 128,
    };
    if valid { Ok(()) } else { Err(HubError::InvalidCommand) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backpressure_keeps_only_newest_events() {
        let (hub, _) = MobileHub::with_capacity(2);
        let client = hub.connect("phone", |_| true).unwrap();
        for sequence in 1..=3 {
            hub.publish(Event::TurnFinished { agent_id: "a".into(), result: sequence.to_string() });
        }
        let first = client.subscriber.recv_timeout(Duration::ZERO).unwrap().unwrap();
        let MobileMessage::Event(Event::TurnFinished { result, .. }) = first.message else { panic!("unexpected event") };
        assert_eq!(result, "2");
    }

    #[test]
    fn a_new_client_receives_the_latest_snapshot() {
        let (hub, _) = MobileHub::new();
        hub.publish(Event::Snapshot { workspaces: Vec::new() });
        let client = hub.connect("phone", |_| true).unwrap();
        assert!(matches!(
            client.subscriber.recv_timeout(Duration::ZERO).unwrap().map(|frame| frame.message),
            Some(MobileMessage::Event(Event::Snapshot { .. }))
        ));
    }

    #[test]
    fn only_authorized_devices_can_connect() {
        let (hub, _) = MobileHub::new();
        assert!(matches!(hub.connect("stranger", |_| false), Err(HubError::Unauthorized)));
        assert!(hub.connect("paired-device", |id| id == "paired-device").is_ok());
    }

    #[test]
    fn authorized_commands_reach_the_app_channel_with_device_identity() {
        let (hub, commands) = MobileHub::new();
        let client = hub.connect("paired", |_| true).unwrap();
        client.send(Command::TerminalInput { agent_id: "t7".into(), text: "ls".into(), enter: true }).unwrap();
        let command = commands.try_recv().unwrap();
        assert_eq!(command.device_id, "paired");
        assert!(matches!(command.command, Command::TerminalInput { agent_id, .. } if agent_id == "t7"));
    }

    #[test]
    fn pacing_and_quality_inputs_are_bounded() {
        assert!(validate_command(&Command::SubscribeFrames { agent_id: "a".into(), max_fps: 31, quality: 80 }).is_err());
        assert!(validate_command(&Command::SubscribeFrames { agent_id: "a".into(), max_fps: 12, quality: 80 }).is_ok());
    }

    #[test]
    fn frame_pacer_limits_frequency_without_drifting_after_delays() {
        let mut pacer = FramePacer::new(10).unwrap();
        assert!(pacer.should_send(100));
        assert!(!pacer.should_send(199));
        assert!(pacer.should_send(200));
        assert!(pacer.should_send(450));
    }
}
