use crate::{
    device::{build_device, supported_chat, ConnectionState, PairState},
    normalize_phone, BoxError, Error, Event, RateLimit, Request, Response, Store,
};
use gsh_ipc::whatsapp::{state_dir, DaemonListener};
use serde_json::{json, Value};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{runtime::Runtime, task::JoinHandle};
use whatsapp_rust::{pair_code::PairCodeOptions, Client, Jid};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(28);

pub fn daemon_main() -> Result<(), BoxError> {
    let listener = DaemonListener::bind()?;
    let directory = state_dir()?;
    let mut daemon = Daemon {
        store: Store::open(directory.join("policy.sqlite"))?,
        directory,
        limiter: RateLimit::per_minute(10),
        runtime: tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?,
        device: None,
        next_id: 0,
    };
    if daemon.store.privacy_accepted()? {
        daemon.start_device()?;
    }

    let shutdown = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&shutdown);
    daemon.runtime.spawn(async move {
        whatsapp_rust::prelude::shutdown_signal().await;
        signal.store(true, Ordering::Release);
    });

    while !shutdown.load(Ordering::Acquire) {
        let mut connection = match listener.accept() {
            Ok(connection) => connection,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(40));
                continue;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        let result = connection
            .read_request()
            .map_err(BoxError::from)
            .and_then(|request| daemon.handle(request));
        let response = match result {
            Ok(data) => Response::Ok { data },
            Err(error) => Response::Error {
                message: error.to_string(),
            },
        };
        // A client that closes early cannot stop the daemon or roll back an approval.
        let _ = connection.respond(response);
    }

    if let Some(device) = daemon.device.take() {
        let _report = daemon.runtime.block_on(device.client.shutdown());
        daemon.runtime.block_on(device.runner)?;
    }
    Ok(())
}

struct Daemon {
    runtime: Runtime,
    store: Store,
    directory: PathBuf,
    limiter: RateLimit,
    device: Option<Device>,
    next_id: u64,
}

struct Device {
    client: Arc<Client>,
    runner: JoinHandle<()>,
    state: ConnectionState,
    qr: Arc<Mutex<Option<Qr>>>,
}

struct Qr {
    issued: Instant,
    valid_for: Duration,
    value: String,
    modules: Vec<Vec<bool>>,
}

impl Daemon {
    fn start_device(&mut self) -> Result<&Device, BoxError> {
        if self
            .device
            .as_ref()
            .is_none_or(|device| device.runner.is_finished())
        {
            self.device = Some(Device::start(&self.runtime, &self.directory)?);
        }
        self.device
            .as_ref()
            .ok_or_else(|| "WhatsApp client is unavailable".into())
    }

    fn handle(&mut self, request: Request) -> Result<Value, BoxError> {
        let accepted = self.store.privacy_accepted()?;
        match request {
            Request::Status => Ok(self.status()),
            Request::Privacy => Ok(json!({"accepted": accepted})),
            Request::AcceptPrivacy => {
                self.store.accept_privacy()?;
                Ok(json!({"accepted": true}))
            }
            _ if !accepted => Err("accept the privacy notice using gsh whatsapp pair".into()),
            Request::Pair { phone } => self.pair(phone),
            Request::PairQr => self.current_qr(),
            Request::Chats => Ok(serde_json::to_value(self.store.chats()?)?),
            Request::Read { chat, limit } => Ok(serde_json::to_value(
                self.store
                    .read(&normalize_chat(&chat)?, limit.unwrap_or(100))?,
            )?),
            Request::Allow { chat } => {
                let chat = normalize_chat(&chat)?;
                self.store.allow(&chat)?;
                Ok(json!({"allowed": chat}))
            }
            Request::Disallow { chat } => {
                let chat = normalize_chat(&chat)?;
                self.store.disallow(&chat)?;
                Ok(json!({"disallowed": chat}))
            }
            Request::Send { chat, text } => {
                let chat = normalize_chat(&chat)?;
                self.next_id = self
                    .next_id
                    .checked_add(1)
                    .ok_or("request counter exhausted")?;
                let id = format!(
                    "{}-{}-{}",
                    SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
                    std::process::id(),
                    self.next_id
                );
                self.store.request_send(&id, &chat, &text)?;
                Ok(json!({"pending": id}))
            }
            Request::Pending => Ok(serde_json::to_value(self.store.pending()?)?),
            Request::Decide { id, send: false } => Ok(json!({"denied": self.store.deny(&id)?})),
            Request::Decide { id, send: true } => self.send_approved(&id),
        }
    }

    fn status(&self) -> Value {
        let Some(device) = self
            .device
            .as_ref()
            .filter(|device| !device.runner.is_finished())
        else {
            return json!({"connected": false, "state": PairState::Unpaired});
        };
        json!({"connected": device.client.is_session_ready(), "state": device.state.state()})
    }

    fn pair(&mut self, phone: Option<String>) -> Result<Value, BoxError> {
        let phone = phone.as_deref().map(normalize_phone).transpose()?;
        let client = Arc::clone(&self.start_device()?.client);
        if client.is_logged_in() {
            return Ok(json!({"linked": true}));
        }
        if let Some(phone_number) = phone {
            let code = self.runtime.block_on(async {
                tokio::time::timeout(OPERATION_TIMEOUT, async {
                    client
                        .wait_for_socket_ready(Duration::from_secs(15))
                        .await?;
                    let options = PairCodeOptions {
                        phone_number,
                        ..Default::default()
                    };
                    Ok::<_, BoxError>(client.pair_with_code(options).await?)
                })
                .await?
            })?;
            return Ok(json!({"code": code}));
        }
        self.current_qr()
    }

    fn current_qr(&self) -> Result<Value, BoxError> {
        let device = self
            .device
            .as_ref()
            .filter(|device| !device.runner.is_finished())
            .ok_or("pairing session closed; run gsh whatsapp pair again")?;
        if device.client.is_logged_in() {
            return Ok(json!({"linked": true}));
        }
        let qr = device.qr.lock().map_err(|_| "pairing state unavailable")?;
        if let Some(qr) = qr
            .as_ref()
            .filter(|qr| device.client.is_socket_ready() && qr.issued.elapsed() < qr.valid_for)
        {
            return Ok(json!({"qr": qr.value, "modules": qr.modules}));
        }
        Ok(json!({"waiting": true}))
    }

    fn send_approved(&mut self, id: &str) -> Result<Value, BoxError> {
        let client = self
            .device
            .as_ref()
            .filter(|device| device.client.is_session_ready())
            .map(|device| Arc::clone(&device.client))
            .ok_or("WhatsApp is not connected")?;

        let Some(pending) = self.store.approve(id, unix_seconds(), &mut self.limiter)? else {
            return Err("the request is no longer pending".into());
        };
        let jid: Jid = normalize_chat(&pending.chat)?.parse()?;
        // An interrupted send may already have reached WhatsApp. The durable
        // approved attempt is never sent again by this request.
        self.runtime.block_on(async {
            tokio::time::timeout(OPERATION_TIMEOUT, client.send_text(jid, pending.text)).await
        })??;
        self.store.record_sent(&pending.id, unix_seconds())?;
        Ok(json!({"sent": pending.id}))
    }
}

impl Device {
    fn start(runtime: &Runtime, directory: &Path) -> Result<Self, BoxError> {
        let inbound = Store::open(directory.join("policy.sqlite"))?;
        let (mut events, bot, state) =
            runtime.block_on(build_device(None, &directory.join("session.sqlite")))?;
        let client = bot.client();
        let runner = runtime.spawn(async move {
            let outcome = bot.run().await;
            eprintln!("WhatsApp client stopped: {outcome:?}");
        });
        let qr = Arc::new(Mutex::new(None));
        let current_qr = Arc::clone(&qr);
        runtime.spawn_blocking(move || {
            while let Some(event) = events.blocking_recv() {
                let next = match event {
                    Event::Qr {
                        value,
                        modules,
                        valid_for,
                    } => Some(Qr {
                        issued: Instant::now(),
                        valid_for,
                        value,
                        modules,
                    }),
                    Event::MessageReceived { chat, sender, text } => {
                        if let Err(error) =
                            inbound.record_inbound(&chat, &sender, &text, unix_seconds())
                        {
                            eprintln!("WhatsApp inbound storage: {error}");
                        }
                        continue;
                    }
                    Event::Connected | Event::Disconnected { .. } | Event::PairCode { .. } => None,
                };
                if let Ok(mut slot) = current_qr.lock() {
                    *slot = next;
                }
            }
        });
        Ok(Self {
            client,
            runner,
            state,
            qr,
        })
    }
}

pub fn normalize_chat(chat: &str) -> Result<String, BoxError> {
    if chat.len() > 128
        || chat
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        || crate::sanitize_untrusted(chat) != chat
    {
        return Err(Error::Invalid("invalid conversation JID").into());
    }
    let jid: Jid = chat.parse()?;
    if !supported_chat(&jid) {
        return Err(Error::Invalid("use a WhatsApp user or group JID").into());
    }
    Ok(jid.to_string())
}

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broadcast_and_device_addresses_cannot_be_allowed() {
        for chat in [
            "status@broadcast",
            "@g.us",
            "5511999999999:1@s.whatsapp.net",
            "5511 @s.whatsapp.net",
        ] {
            assert!(normalize_chat(chat).is_err(), "{chat}");
        }
        assert_eq!(normalize_chat("123@g.us").unwrap(), "123@g.us");
    }
}
