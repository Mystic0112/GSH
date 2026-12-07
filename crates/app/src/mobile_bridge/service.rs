use std::time::Duration;

use gsh_ipc::PendingCommand;
use gsh_mobile::{serve_iroh, MobileEndpoint};
use iced::Task;
use serde_json::{json, Value};
use tokio::sync::{oneshot, watch};

use crate::{labels, Msg};

use super::hub;

#[derive(Clone)]
enum State {
    Starting,
    Ready(MobileEndpoint),
    Failed,
    Stopping,
}

struct Listener {
    state: watch::Receiver<State>,
    stop: Option<oneshot::Sender<()>>,
}

#[derive(Default)]
pub(crate) struct Service {
    listener: Option<Listener>,
}

impl Service {
    pub(crate) fn has_listener(&self) -> bool {
        self.listener.is_some()
    }

    pub fn reconcile(&mut self, enabled: bool) -> Task<Msg> {
        if let Some(listener) = &mut self.listener {
            if !enabled && listener.stop.take().is_some() {
                hub().close();
            }
            if (listener.stop.is_none() || !enabled) && listener.state.has_changed().is_err() {
                self.listener = None;
            }
        }
        if !enabled || self.listener.is_some() {
            return Task::none();
        }

        let (stop, stopped) = oneshot::channel();
        let (report, state) = watch::channel(State::Starting);
        self.listener = Some(Listener {
            state,
            stop: Some(stop),
        });
        Task::perform(run_listener(stopped, report), |()| Msg::Noop)
    }

    pub fn retry_failed(&mut self) {
        if self
            .listener
            .as_ref()
            .is_some_and(|listener| matches!(&*listener.state.borrow(), State::Failed))
        {
            self.listener = None;
        }
    }

    pub fn status(&self, enabled: bool) -> Value {
        let Some(listener) = &self.listener else {
            return json!({"enabled":enabled,"status":"stopped"});
        };
        if listener.stop.is_none() {
            return json!({"enabled":enabled,"status":"stopping"});
        }
        match &*listener.state.borrow() {
            State::Starting => json!({"enabled":enabled,"status":"starting"}),
            State::Ready(endpoint) => {
                json!({"enabled":enabled,"status":"running","node_id":endpoint.node_id()})
            }
            State::Failed => json!({"enabled":enabled,"status":"failed"}),
            State::Stopping => json!({"enabled":enabled,"status":"stopping"}),
        }
    }

    pub fn pair(&self, command: PendingCommand) -> Task<Msg> {
        let Some(listener) = self
            .listener
            .as_ref()
            .filter(|listener| listener.stop.is_some())
        else {
            let _ = command.reply.send(failure(labels::MOBILE_STOPPING));
            return Task::none();
        };
        let state = listener.state.clone();
        Task::perform(
            async move {
                let response =
                    match tokio::time::timeout(Duration::from_secs(8), pairing(state)).await {
                        Ok(Ok(data)) => json!({"ok":true,"data":data}),
                        Ok(Err(error)) => failure(error),
                        Err(_) => failure(labels::MOBILE_START_TIMEOUT),
                    };
                let _ = command.reply.send(response);
            },
            |()| Msg::Noop,
        )
    }
}

async fn run_listener(mut stop: oneshot::Receiver<()>, report: watch::Sender<State>) {
    let endpoint = tokio::select! {
        biased;
        _ = &mut stop => return,
        result = MobileEndpoint::bind() => match result {
            Ok(endpoint) => endpoint,
            Err(error) => {
                eprintln!("{}: {error}", labels::MOBILE_START_ERROR);
                report.send_replace(State::Failed);
                return;
            }
        }
    };
    report.send_replace(State::Ready(endpoint.clone()));
    let failed = tokio::select! {
        biased;
        _ = stop => false,
        () = serve_iroh(&endpoint, hub()) => true,
    };
    report.send_replace(State::Stopping);
    endpoint.close().await;
    drop(endpoint);
    if failed {
        report.send_replace(State::Failed);
    }
}

async fn pairing(mut state: watch::Receiver<State>) -> Result<Value, &'static str> {
    loop {
        let status = state.borrow_and_update().clone();
        match status {
            State::Starting => {
                state
                    .changed()
                    .await
                    .map_err(|_| labels::MOBILE_START_ERROR)?;
            }
            State::Ready(endpoint) => {
                return tokio::task::spawn_blocking(move || {
                    let ticket = endpoint
                        .pairing_ticket()
                        .map_err(|_| labels::MOBILE_PAIRING_ERROR)?;
                    let encoded = ticket.encode().map_err(|_| labels::MOBILE_PAIRING_ERROR)?;
                    let qr = ticket
                        .qr_terminal()
                        .map_err(|_| labels::MOBILE_PAIRING_ERROR)?;
                    Ok(json!({
                        "enabled":true,
                        "status":"running",
                        "node_id":ticket.node_id,
                        "expires_at":ticket.expires_at,
                        "ticket":encoded,
                        "qr":qr,
                    }))
                })
                .await
                .map_err(|_| labels::MOBILE_PAIRING_ERROR)?;
            }
            State::Failed => return Err(labels::MOBILE_START_ERROR),
            State::Stopping => return Err(labels::MOBILE_STOPPING),
        }
    }
}

fn failure(error: &str) -> Value {
    json!({"ok":false,"error":error})
}
