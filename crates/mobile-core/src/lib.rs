#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod model;
mod pairing;
mod session;
mod state;

use std::sync::Arc;

use gsh_mobile::{Command, PermissionDecision};
use tokio::{runtime::Runtime, sync::mpsc, task::spawn_blocking};

pub use model::*;
pub use pairing::{parse_pairing_qr, PairingInfo, SecureStore, SecureStoreError};
pub use state::StateListener;

use pairing::{parse_ticket, Device};
use session::Pairing;
use state::{queue_error, Shared};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ClientError {
    #[error("InvalidTicket")]
    InvalidTicket,
    #[error("ExpiredTicket")]
    ExpiredTicket,
    #[error("InvalidDeviceName")]
    InvalidDeviceName,
    #[error("InvalidCommand")]
    InvalidCommand,
    #[error("RequestUnavailable")]
    RequestUnavailable,
    #[error("TooManySubscriptions")]
    TooManySubscriptions,
    #[error("QueueFull")]
    QueueFull,
    #[error("NotConnected")]
    NotConnected,
    #[error("RuntimeUnavailable")]
    RuntimeUnavailable,
}

enum Operation {
    Pair(Pairing),
    Connect,
    Disconnect,
    Unpair,
}

#[derive(uniffi::Object)]
pub struct MobileClient {
    runtime: Option<Runtime>,
    operations: mpsc::Sender<Operation>,
    shared: Arc<Shared>,
}

#[uniffi::export]
impl MobileClient {
    #[uniffi::constructor]
    pub fn new(
        store: Arc<dyn SecureStore>,
        listener: Arc<dyn StateListener>,
    ) -> Result<Arc<Self>, ClientError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|_| ClientError::RuntimeUnavailable)?;
        let (shared, observations) = Shared::new();
        let (operations, receive) = mpsc::channel(4);
        let handle = runtime.handle().clone();
        let observed = Arc::downgrade(&shared);
        runtime.spawn_blocking(move || handle.block_on(observations.run(observed, listener)));
        runtime.spawn(worker(shared.clone(), store, receive));
        Ok(Arc::new(Self {
            runtime: Some(runtime),
            operations,
            shared,
        }))
    }

    pub fn pair(&self, payload: String, device_name: String) -> Result<(), ClientError> {
        let ticket = parse_ticket(&payload)?;
        let name = device_name.trim();
        if name.is_empty()
            || name.len() > 150
            || name.chars().count() > 64
            || name.chars().any(char::is_control)
        {
            return Err(ClientError::InvalidDeviceName);
        }
        self.operation(Operation::Pair(Pairing {
            ticket,
            name: name.to_owned(),
        }))
    }

    pub fn connect(&self) -> Result<(), ClientError> {
        self.operation(Operation::Connect)
    }

    pub fn disconnect(&self) -> Result<(), ClientError> {
        self.operation(Operation::Disconnect)
    }

    pub fn unpair(&self) -> Result<(), ClientError> {
        self.operation(Operation::Unpair)
    }

    pub fn snapshot(&self) -> StateSnapshot {
        self.shared.snapshot()
    }

    pub fn approve(&self, request_id: String) -> Result<(), ClientError> {
        self.permission(request_id, PermissionDecision::Approve)
    }

    pub fn deny(&self, request_id: String) -> Result<(), ClientError> {
        self.permission(request_id, PermissionDecision::Deny)
    }

    pub fn always_allow(&self, request_id: String) -> Result<(), ClientError> {
        self.permission(request_id, PermissionDecision::AlwaysAllow)
    }

    pub fn answer_question(
        &self,
        request_id: String,
        answer_json: String,
    ) -> Result<(), ClientError> {
        if answer_json.len() > 64 * 1024 {
            return Err(ClientError::InvalidCommand);
        }
        let answer = serde_json::from_str(&answer_json).map_err(|_| ClientError::InvalidCommand)?;
        self.shared
            .enqueue(Command::AnswerQuestion { request_id, answer })
    }

    pub fn plan_decision(
        &self,
        request_id: String,
        decision: PlanDecision,
    ) -> Result<(), ClientError> {
        self.shared.enqueue(Command::PlanDecision {
            request_id,
            decision: decision.into(),
        })
    }

    pub fn send_message(
        &self,
        agent_id: String,
        text: String,
        target: MessageTarget,
    ) -> Result<(), ClientError> {
        let command = match target {
            MessageTarget::Chat => Command::ChatMessage { agent_id, text },
            MessageTarget::Terminal => Command::TerminalInput {
                agent_id,
                text,
                enter: true,
            },
        };
        self.shared.enqueue(command)
    }

    pub fn subscribe_frames(
        &self,
        agent_id: String,
        fps: u8,
        quality: u8,
    ) -> Result<(), ClientError> {
        self.shared.enqueue(Command::SubscribeFrames {
            agent_id,
            max_fps: fps,
            quality,
        })
    }

    pub fn unsubscribe_frames(&self, agent_id: String) -> Result<(), ClientError> {
        self.shared.enqueue(Command::UnsubscribeFrames { agent_id })
    }

    pub fn ping(&self, nonce: String) -> Result<(), ClientError> {
        if nonce == session::INTERNAL_NONCE {
            return Err(ClientError::InvalidCommand);
        }
        self.shared.enqueue(Command::Ping { nonce })
    }
}

impl MobileClient {
    fn operation(&self, operation: Operation) -> Result<(), ClientError> {
        self.operations.try_send(operation).map_err(queue_error)
    }

    fn permission(
        &self,
        request_id: String,
        decision: PermissionDecision,
    ) -> Result<(), ClientError> {
        self.shared.enqueue(Command::PermissionDecision {
            request_id,
            decision,
        })
    }
}

impl Drop for MobileClient {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            // UniFFI can release the last reference from inside a listener callback.
            runtime.shutdown_background();
        }
    }
}

async fn worker(
    shared: Arc<Shared>,
    store: Arc<dyn SecureStore>,
    mut operations: mpsc::Receiver<Operation>,
) {
    let mut next = operations.recv().await;
    while let Some(operation) = next {
        match operation {
            Operation::Disconnect => shared.transition(ConnectionState::Disconnected, None),
            Operation::Unpair => {
                shared.transition(ConnectionState::Disconnected, None);
                let store = store.clone();
                if !matches!(spawn_blocking(move || store.delete()).await, Ok(Ok(()))) {
                    shared.transition(ConnectionState::Disconnected, Some(Failure::SecureStorage));
                }
            }
            Operation::Pair(_) | Operation::Connect => {
                shared.transition(ConnectionState::Connecting, None);
                let store = store.clone();
                let prepared = spawn_blocking(move || match operation {
                    Operation::Pair(request) => Device::prepare(store.as_ref(), &request.ticket)
                        .map(|device| (device, Some(request))),
                    _ => Device::load(store.as_ref())?
                        .map(|device| (device, None))
                        .ok_or(Failure::NotPaired),
                })
                .await
                .unwrap_or(Err(Failure::SecureStorage));
                match prepared {
                    Ok((device, pairing)) => {
                        next = tokio::select! {
                            biased;
                            op = operations.recv() => op,
                            () = session::run(&shared, &device, pairing) => operations.recv().await,
                        };
                        continue;
                    }
                    Err(failure) => shared.transition(ConnectionState::Disconnected, Some(failure)),
                }
            }
        }
        next = operations.recv().await;
    }
}

#[cfg(test)]
mod tests;
