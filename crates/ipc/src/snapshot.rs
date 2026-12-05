//! Canal de snapshots da ilha. Unix usa socket privado; Windows usa TCP local
//! com token herdado pelo processo filho. Cada atualização é uma linha JSON.
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[cfg(windows)]
use std::net::{Ipv4Addr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct IslandSnapshot {
    pub agents: Vec<SnapshotAgent>,
    pub working: usize,
    pub waiting: usize,
    pub finished: usize,
    pub warnings: Vec<String>,
    pub island_store: serde_json::Value,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SnapshotAgent {
    pub tab_id: String,
    pub title: String,
    pub workspace: String,
    pub state: String,
    pub harness: Option<String>,
    pub ask: Option<SnapshotAsk>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SnapshotAsk {
    pub id: String,
    pub tool_name: String,
    pub input_summary: String,
    pub input: serde_json::Value,
    pub always_rule: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "snapshot", rename_all = "camelCase")]
pub enum SnapshotFrame {
    Snapshot(IslandSnapshot),
    Heartbeat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SnapshotCommand {
    RevealTab {
        #[serde(rename = "tabId")]
        tab_id: String,
    },
    DecidePermission {
        #[serde(rename = "askId")]
        ask_id: String,
        decision: String,
    },
    StoreChanged {
        expected: serde_json::Value,
        store: serde_json::Value,
    },
}

#[derive(Debug, Clone)]
struct Shared {
    latest: Arc<(Mutex<(u64, String)>, Condvar)>,
    stop: Arc<AtomicBool>,
}

/// Servidor de snapshots do app. `publish` só troca estado; conexões recebem
/// dados quando a geração muda, nunca recebem linhas periódicas repetidas.
pub struct SnapshotServer {
    shared: Shared,
    thread: Option<JoinHandle<()>>,
    #[cfg(unix)]
    path: PathBuf,
    #[cfg(windows)]
    port: u16,
    #[cfg(windows)]
    token: String,
    #[cfg(windows)]
    commands: mpsc::Receiver<SnapshotCommand>,
    #[cfg(unix)]
    commands: mpsc::Receiver<SnapshotCommand>,
}

impl SnapshotServer {
    pub fn start(gsh_dir: PathBuf) -> io::Result<Self> {
        std::fs::create_dir_all(&gsh_dir)?;
        let shared = Shared {
            latest: Arc::new((Mutex::new((0, String::from("{}"))), Condvar::new())),
            stop: Arc::new(AtomicBool::new(false)),
        };
        let (command_tx, command_rx) = mpsc::channel();
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileTypeExt;
            let path = gsh_dir.join("island-overlay.sock");
            if let Ok(meta) = std::fs::symlink_metadata(&path) {
                if !meta.file_type().is_socket() {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "snapshot path occupied",
                    ));
                }
                std::fs::remove_file(&path)?;
            }
            let listener = crate::server::bind_private_unix(&path).map_err(io::Error::other)?;
            let worker = shared.clone();
            let thread = thread::Builder::new()
                .name("gsh-island-snapshot".into())
                .spawn(move || {
                    while !worker.stop.load(Ordering::Acquire) {
                        match listener.accept() {
                            Ok((stream, _)) => {
                                let client = worker.clone();
                                let tx = command_tx.clone();
                                let _ = thread::Builder::new()
                                    .name("gsh-island-snapshot-client".into())
                                    .spawn(move || serve_unix(stream, &client, tx));
                            }
                            Err(_) => break,
                        }
                    }
                })?;
            Ok(Self {
                shared,
                thread: Some(thread),
                path,
                commands: command_rx,
            })
        }
        #[cfg(windows)]
        {
            use getrandom::fill;
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            let port = listener.local_addr()?.port();
            let mut bytes = [0_u8; 32];
            fill(&mut bytes).map_err(io::Error::other)?;
            let token = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
            let worker = shared.clone();
            let auth = token.clone();
            let thread = thread::Builder::new()
                .name("gsh-island-snapshot".into())
                .spawn(move || {
                    while !worker.stop.load(Ordering::Acquire) {
                        match listener.accept() {
                            Ok((stream, _)) => {
                                let client = worker.clone();
                                let auth = auth.clone();
                                let tx = command_tx.clone();
                                let _ = thread::Builder::new()
                                    .name("gsh-island-snapshot-client".into())
                                    .spawn(move || serve_tcp(stream, &client, &auth, tx));
                            }
                            Err(_) => break,
                        }
                    }
                })?;
            Ok(Self {
                shared,
                thread: Some(thread),
                port,
                token,
                commands: command_rx,
            })
        }
    }

    pub fn publish(&self, snapshot: &IslandSnapshot) {
        let Ok(json) = serde_json::to_string(snapshot) else {
            return;
        };
        if let Ok(mut current) = self.shared.latest.0.lock() {
            if current.1 != json {
                current.0 = current.0.saturating_add(1);
                current.1 = json;
                self.shared.latest.1.notify_all();
            }
        }
    }

    pub fn client_env(&self) -> Vec<(&'static str, String)> {
        #[cfg(unix)]
        {
            vec![(
                "GSH_ISLAND_SNAPSHOT_SOCK",
                self.path.to_string_lossy().into_owned(),
            )]
        }
        #[cfg(windows)]
        {
            vec![
                ("GSH_ISLAND_SNAPSHOT_PORT", self.port.to_string()),
                ("GSH_ISLAND_SNAPSHOT_TOKEN", self.token.clone()),
            ]
        }
        #[cfg(not(any(unix, windows)))]
        {
            Vec::new()
        }
    }

    pub fn take_commands(&self) -> Vec<SnapshotCommand> {
        self.commands.try_iter().collect()
    }
}

impl Drop for SnapshotServer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.latest.1.notify_all();
        #[cfg(unix)]
        {
            let _ = UnixStream::connect(&self.path);
        }
        #[cfg(windows)]
        {
            let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub struct SnapshotClient;

impl SnapshotClient {
    /// Connects, validates Windows token, and streams snapshots until EOF.
    pub fn connect_and_read(mut receive: impl FnMut(SnapshotFrame)) -> io::Result<()> {
        #[cfg(unix)]
        {
            let path = std::env::var_os("GSH_ISLAND_SNAPSHOT_SOCK").ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "snapshot socket missing")
            })?;
            let stream = UnixStream::connect(PathBuf::from(path))?;
            read_lines(stream, &mut receive)
        }
        #[cfg(windows)]
        {
            let port = std::env::var("GSH_ISLAND_SNAPSHOT_PORT")
                .map_err(io::Error::other)?
                .parse::<u16>()
                .map_err(io::Error::other)?;
            let token = std::env::var("GSH_ISLAND_SNAPSHOT_TOKEN").map_err(io::Error::other)?;
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
            let mut writer = stream.try_clone()?;
            writeln!(writer, "{token}")?;
            read_lines(stream, &mut receive)
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = &mut receive;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "snapshot IPC unsupported",
            ))
        }
    }

    pub fn send_command(command: &SnapshotCommand) -> io::Result<()> {
        let line = serde_json::to_string(command).map_err(io::Error::other)?;
        #[cfg(unix)]
        {
            let path = std::env::var_os("GSH_ISLAND_SNAPSHOT_SOCK").ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "snapshot socket missing")
            })?;
            let mut stream = UnixStream::connect(PathBuf::from(path))?;
            writeln!(stream, "{line}")
        }
        #[cfg(windows)]
        {
            let port = std::env::var("GSH_ISLAND_SNAPSHOT_PORT")
                .map_err(io::Error::other)?
                .parse::<u16>()
                .map_err(io::Error::other)?;
            let token = std::env::var("GSH_ISLAND_SNAPSHOT_TOKEN").map_err(io::Error::other)?;
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
            writeln!(stream, "{token}")?;
            writeln!(stream, "{line}")
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = line;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "snapshot IPC unsupported",
            ))
        }
    }
}

fn read_lines(stream: impl io::Read, receive: &mut impl FnMut(SnapshotFrame)) -> io::Result<()> {
    for line in BufReader::new(stream).lines() {
        let line = line?;
        if let Ok(frame) = serde_json::from_str::<SnapshotFrame>(&line) {
            receive(frame);
        }
    }
    Ok(())
}

#[cfg(unix)]
fn serve_unix(mut stream: UnixStream, shared: &Shared, tx: mpsc::Sender<SnapshotCommand>) {
    let Ok(reader) = stream.try_clone() else {
        return;
    };
    let _ = thread::Builder::new()
        .name("gsh-island-command-reader".into())
        .spawn(move || read_commands(reader, tx));
    serve_writer(&mut stream, shared);
}

#[cfg(windows)]
fn serve_tcp(
    mut stream: TcpStream,
    shared: &Shared,
    token: &str,
    tx: mpsc::Sender<SnapshotCommand>,
) {
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(clone);
    let mut supplied = String::new();
    if reader.read_line(&mut supplied).is_err() || !crate::token_matches(token, supplied.trim_end())
    {
        return;
    }
    let _ = thread::Builder::new()
        .name("gsh-island-command-reader".into())
        .spawn(move || read_command_lines(reader, tx));
    serve_writer(&mut stream, shared);
}

#[cfg(unix)]
fn read_commands(reader: impl io::Read, tx: mpsc::Sender<SnapshotCommand>) {
    read_command_lines(BufReader::new(reader), tx);
}

fn read_command_lines(reader: impl io::Read, tx: mpsc::Sender<SnapshotCommand>) {
    let mut raw = String::new();
    let mut limited = io::Read::take(reader, 65_537);
    if io::Read::read_to_string(&mut limited, &mut raw).is_err() || raw.len() > 65_536 {
        return;
    }
    let mut lines = raw.lines();
    let Some(line) = lines.next() else {
        return;
    };
    if lines.next().is_some() {
        return;
    }
    if let Ok(command) = serde_json::from_str::<SnapshotCommand>(line) {
        let _ = tx.send(command);
    }
}

fn serve_writer(stream: &mut impl Write, shared: &Shared) {
    let mut sent = None;
    while !shared.stop.load(Ordering::Acquire) {
        let state = match shared.latest.0.lock() {
            Ok(state) => state,
            Err(_) => break,
        };
        let (state, timeout) =
            match shared
                .latest
                .1
                .wait_timeout_while(state, Duration::from_secs(2), |value| {
                    sent == Some(value.0) && !shared.stop.load(Ordering::Acquire)
                }) {
                Ok(result) => result,
                Err(_) => break,
            };
        if shared.stop.load(Ordering::Acquire) {
            break;
        }
        let current = state.clone();
        drop(state);
        if sent != Some(current.0) {
            let frame = serde_json::json!({"type":"snapshot","snapshot":serde_json::from_str::<IslandSnapshot>(&current.1).ok()});
            if writeln!(stream, "{frame}")
                .and_then(|_| stream.flush())
                .is_err()
            {
                break;
            }
            sent = Some(current.0);
        } else if timeout.timed_out()
            && writeln!(stream, "{{\"type\":\"heartbeat\"}}")
                .and_then(|_| stream.flush())
                .is_err()
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_protocol_round_trips_snapshot_and_heartbeat() {
        let snapshot = IslandSnapshot {
            agents: vec![SnapshotAgent {
                tab_id: "t1".into(),
                title: "A".into(),
                workspace: "repo".into(),
                state: "working".into(),
                harness: Some("codex".into()),
                ask: None,
            }],
            working: 1,
            waiting: 0,
            finished: 0,
            warnings: Vec::new(),
            island_store: serde_json::json!({"version": 1}),
        };
        let frame = SnapshotFrame::Snapshot(snapshot.clone());
        let line = serde_json::to_string(&frame).unwrap();
        assert_eq!(serde_json::from_str::<SnapshotFrame>(&line).unwrap(), frame);
        assert_eq!(
            serde_json::from_str::<SnapshotFrame>(r#"{"type":"heartbeat"}"#).unwrap(),
            SnapshotFrame::Heartbeat
        );
    }

    #[test]
    fn command_lines_are_delivered_to_the_main_process() {
        let (tx, rx) = mpsc::channel();
        read_command_lines(
            std::io::Cursor::new("{\"type\":\"revealTab\",\"tabId\":\"t1\"}\n"),
            tx,
        );
        assert_eq!(
            rx.recv().unwrap(),
            SnapshotCommand::RevealTab {
                tab_id: String::from("t1")
            }
        );
    }

    #[test]
    fn store_change_command_carries_its_expected_base() {
        let command = SnapshotCommand::StoreChanged {
            expected: serde_json::json!({"version": 1, "timers": []}),
            store: serde_json::json!({"version": 1, "timers": [{"id": "timer-1"}]}),
        };
        let line = serde_json::to_string(&command).unwrap();
        assert_eq!(
            serde_json::from_str::<SnapshotCommand>(&line).unwrap(),
            command
        );
    }
}
