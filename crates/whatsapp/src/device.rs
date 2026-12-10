use crate::{normalize_phone, qr_modules, BoxError};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc::{self, Receiver};
use whatsapp_rust::{
    bot::Bot,
    pair_code::PairCodeOptions,
    prelude::{Event as WaEvent, EventDelivery, EventKind, MessageExt, SqliteStore},
    ConnectAdmission, Jid, Server,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    MessageReceived {
        chat: String,
        sender: String,
        text: String,
    },
    Connected,
    Disconnected {
        reason: String,
    },
    Qr {
        value: String,
        modules: Vec<Vec<bool>>,
        valid_for: Duration,
    },
    PairCode {
        value: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub(crate) enum PairState {
    Unpaired,
    WaitingForQr,
    WaitingForCode,
    Connected,
    Reconnecting { attempt: u32 },
}

#[derive(Debug)]
struct Pairing {
    state: PairState,
    first_dial: bool,
    failures: u32,
}

impl Pairing {
    fn new() -> Self {
        Self {
            state: PairState::Unpaired,
            first_dial: true,
            failures: 0,
        }
    }

    fn before_dial(&mut self) -> Duration {
        if self.first_dial {
            self.first_dial = false;
            return Duration::ZERO;
        }

        let seconds = (1_u64 << self.failures.min(6)).min(60);
        self.failures = self.failures.saturating_add(1);
        self.state = PairState::Reconnecting {
            attempt: self.failures,
        };
        Duration::from_secs(seconds)
    }

    fn observe(&mut self, event: &Event) {
        match event {
            Event::Qr { .. } => self.state = PairState::WaitingForQr,
            Event::PairCode { .. } => self.state = PairState::WaitingForCode,
            Event::Connected => {
                self.state = PairState::Connected;
                self.failures = 0;
            }
            Event::Disconnected { .. } => {
                self.state = PairState::Reconnecting {
                    attempt: self.failures,
                };
            }
            Event::MessageReceived { .. } => {}
        }
    }
}

#[derive(Clone)]
pub(crate) struct ConnectionState(Arc<Mutex<Pairing>>);

impl ConnectionState {
    pub(crate) fn state(&self) -> PairState {
        self.0
            .lock()
            .map_or(PairState::Unpaired, |pairing| pairing.state)
    }

    fn observe(&self, event: &Event) {
        if let Ok(mut pairing) = self.0.lock() {
            pairing.observe(event);
        }
    }
}

impl ConnectAdmission for ConnectionState {
    fn delay(&self) -> Duration {
        // The SDK still owns its network backoff and server throttling. This
        // delay establishes a GSH minimum between consecutive failed dials.
        self.0
            .lock()
            .map_or(Duration::from_secs(60), |mut pairing| pairing.before_dial())
    }
}

pub async fn linked_device(
    phone: Option<String>,
    database: &Path,
) -> Result<(Receiver<Event>, Bot), BoxError> {
    let (events, bot, _) = build_device(phone, database).await?;
    Ok((events, bot))
}

pub(crate) async fn build_device(
    phone: Option<String>,
    database: &Path,
) -> Result<(Receiver<Event>, Bot, ConnectionState), BoxError> {
    let url = database
        .to_str()
        .ok_or("WhatsApp database path must be Unicode")?;
    let state = ConnectionState(Arc::new(Mutex::new(Pairing::new())));
    let (tx, rx) = mpsc::channel(256);
    let event_tx = tx.clone();
    let event_state = state.clone();
    let mut builder = Bot::builder()
        .with_backend(SqliteStore::open(url).await?)
        .with_connect_admission(state.clone())
        .with_event_delivery(EventDelivery::Ordered { capacity: 512 })
        .skip_history_sync()
        .on_event_for(
            &[
                EventKind::Connected,
                EventKind::Disconnected,
                EventKind::LoggedOut,
                EventKind::PairingQrCode,
                EventKind::PairingCode,
            ],
            move |event, _client| {
                let tx = event_tx.clone();
                let state = event_state.clone();
                async move {
                    let event = match &*event {
                        WaEvent::Connected(_) => Event::Connected,
                        WaEvent::Disconnected(info) => Event::Disconnected {
                            reason: format!("{:?}", info.reason),
                        },
                        WaEvent::LoggedOut(_) => Event::Disconnected {
                            reason: "logged out".into(),
                        },
                        WaEvent::PairingQrCode(qr) => {
                            let Ok(modules) = qr_modules(&qr.code) else {
                                return;
                            };
                            Event::Qr {
                                value: qr.code.clone(),
                                modules,
                                valid_for: qr.timeout,
                            }
                        }
                        WaEvent::PairingCode(code) => Event::PairCode {
                            value: code.code.clone(),
                        },
                        _ => return,
                    };
                    state.observe(&event);
                    let _ = tx.send(event).await;
                }
            },
        )
        .on_message(move |context| {
            let tx = tx.clone();
            let source = &context.info.source;
            let event = if source.is_from_me || !supported_chat(&source.chat) {
                None
            } else {
                context
                    .message
                    .text_content()
                    .map(|text| Event::MessageReceived {
                        chat: source.chat.to_string(),
                        sender: source.sender.to_string(),
                        text: text.chars().take(4096).collect(),
                    })
            };
            async move {
                if let Some(event) = event {
                    let _ = tx.send(event).await;
                }
            }
        });
    if let Some(phone) = phone {
        builder = builder.with_pair_code(PairCodeOptions {
            phone_number: normalize_phone(&phone)?,
            ..Default::default()
        });
    }
    Ok((rx, builder.build().await?, state))
}

pub(crate) fn supported_chat(jid: &Jid) -> bool {
    !jid.user.is_empty()
        && jid.device == 0
        && jid.agent == 0
        && jid.integrator == 0
        && matches!(jid.server, Server::Group | Server::Pn | Server::Lid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_and_reconnect_follow_the_dial_policy() {
        let mut session = Pairing::new();
        assert_eq!(session.state, PairState::Unpaired);
        assert_eq!(session.before_dial(), Duration::ZERO);
        session.observe(&Event::Qr {
            value: "qr".into(),
            modules: vec![],
            valid_for: Duration::from_secs(30),
        });
        assert_eq!(session.state, PairState::WaitingForQr);
        session.observe(&Event::PairCode {
            value: "12345678".into(),
        });
        assert_eq!(session.state, PairState::WaitingForCode);
        session.observe(&Event::Connected);
        assert_eq!(session.state, PairState::Connected);
        session.observe(&Event::Disconnected {
            reason: "lost socket".into(),
        });
        assert_eq!(session.state, PairState::Reconnecting { attempt: 0 });
        for (attempt, seconds) in [1, 2, 4, 8, 16, 32, 60, 60].into_iter().enumerate() {
            assert_eq!(session.before_dial(), Duration::from_secs(seconds));
            assert_eq!(
                session.state,
                PairState::Reconnecting {
                    attempt: (attempt + 1) as u32
                }
            );
        }
        session.observe(&Event::Connected);
        session.observe(&Event::Disconnected {
            reason: "lost socket".into(),
        });
        assert_eq!(session.before_dial(), Duration::from_secs(1));
    }
}
