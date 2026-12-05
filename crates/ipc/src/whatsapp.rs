//! Local WhatsApp protocol shared by the daemon, CLI, and both island windows.
use crate::local_transport::{self, Listener, LocalStream};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const MAX_REQUEST: u64 = 64 * 1024;
const MAX_RESPONSE: u64 = 20 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSend {
    pub id: String,
    pub chat: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status,
    Privacy,
    AcceptPrivacy,
    Pair { phone: Option<String> },
    PairQr,
    Chats,
    Read { chat: String, limit: Option<usize> },
    Send { chat: String, text: String },
    Allow { chat: String },
    Disallow { chat: String },
    Pending,
    Decide { id: String, send: bool },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Ok { data: Value },
    Error { message: String },
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    token: Option<String>,
    owner_token: Option<String>,
    request: Request,
}

pub fn data_dir() -> io::Result<PathBuf> {
    dirs::data_local_dir()
        .map(|path| path.join("gsh"))
        .ok_or_else(|| io::Error::other("GSH data directory unavailable"))
}

pub fn state_dir() -> io::Result<PathBuf> {
    Ok(data_dir()?.join("whatsapp"))
}

fn endpoint() -> io::Result<PathBuf> {
    Ok(state_dir()?.join("daemon.sock"))
}

fn owner_command(request: &Request) -> bool {
    !matches!(
        request,
        Request::Status | Request::Chats | Request::Read { .. } | Request::Send { .. }
    )
}

fn owner_secret_path() -> io::Result<PathBuf> {
    Ok(state_dir()?.join("owner.token"))
}

pub fn request<T: DeserializeOwned>(request: Request) -> io::Result<T> {
    if owner_command(&request) {
        return Err(access_denied());
    }
    request_at(&endpoint()?, request, None)
}

pub fn owner_request<T: DeserializeOwned>(request: Request) -> io::Result<T> {
    let owner_token = fs::read_to_string(owner_secret_path()?)?;
    request_at(&endpoint()?, request, Some(owner_token))
}

fn request_at<T: DeserializeOwned>(
    path: &Path,
    request: Request,
    owner_token: Option<String>,
) -> io::Result<T> {
    let connection = local_transport::connect_at(path)?;
    let timeout = match &request {
        Request::Decide { send: true, .. } | Request::Pair { phone: Some(_) } => {
            Duration::from_secs(35)
        }
        _ => IO_TIMEOUT,
    };
    let mut stream = connection.stream;
    stream.set_timeouts(Some(timeout), Some(IO_TIMEOUT))?;
    write_frame(
        &mut stream,
        &Envelope {
            token: connection.token,
            owner_token,
            request,
        },
        MAX_REQUEST,
    )?;
    match read_frame(&mut stream, MAX_RESPONSE)? {
        Response::Ok { data } => serde_json::from_value(data).map_err(io::Error::other),
        Response::Error { message } => Err(io::Error::other(message)),
    }
}

pub struct DaemonListener {
    listener: Listener,
    owner_token: String,
}

impl DaemonListener {
    pub fn bind() -> io::Result<Self> {
        let listener = Listener::bind(&endpoint()?)?;
        let path = owner_secret_path()?;
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => fs::remove_file(&path)?,
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "owner token path is occupied",
                ))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }

        let mut random = [0_u8; 32];
        getrandom::fill(&mut random).map_err(io::Error::other)?;
        let owner_token = random
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path)?.write_all(owner_token.as_bytes())?;
        Ok(Self {
            listener,
            owner_token,
        })
    }

    pub fn accept(&self) -> io::Result<DaemonConnection<'_>> {
        let connection = self.listener.accept()?;
        match &connection.stream {
            #[cfg(unix)]
            LocalStream::Unix(stream) => stream.set_nonblocking(false)?,
            #[cfg(windows)]
            LocalStream::Tcp(stream) => stream.set_nonblocking(false)?,
        }
        connection
            .stream
            .set_timeouts(Some(IO_TIMEOUT), Some(IO_TIMEOUT))?;
        Ok(DaemonConnection {
            stream: connection.stream,
            token: connection.token,
            owner_token: &self.owner_token,
        })
    }
}

pub struct DaemonConnection<'a> {
    stream: LocalStream,
    token: Option<String>,
    owner_token: &'a str,
}

impl DaemonConnection<'_> {
    pub fn read_request(&mut self) -> io::Result<Request> {
        let frame: Envelope = read_frame(&mut self.stream, MAX_REQUEST)?;
        let transport_authorized = match (self.token.as_deref(), frame.token.as_deref()) {
            (None, None) => true,
            (Some(expected), Some(received)) => crate::token_matches(expected, received),
            _ => false,
        };
        let owner_authorized = frame
            .owner_token
            .as_deref()
            .is_some_and(|token| crate::token_matches(self.owner_token, token));
        if !transport_authorized || (owner_command(&frame.request) && !owner_authorized) {
            return Err(access_denied());
        }
        Ok(frame.request)
    }

    pub fn respond(&mut self, response: Response) -> io::Result<()> {
        write_frame(&mut self.stream, &response, MAX_RESPONSE)
    }
}

fn access_denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "WhatsApp owner authorization required",
    )
}

fn read_frame<T: DeserializeOwned>(stream: &mut impl Read, max: u64) -> io::Result<T> {
    let mut bytes = Vec::new();
    let count = BufReader::new(stream)
        .take(max + 1)
        .read_until(b'\n', &mut bytes)?;
    if u64::try_from(count).map_or(true, |count| count > max) || bytes.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid frame length or delimiter",
        ));
    }
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

fn write_frame(stream: &mut impl Write, value: &impl Serialize, max: u64) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    if u64::try_from(bytes.len()).map_or(true, |count| count > max) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame exceeds size limit",
        ));
    }
    stream.write_all(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_roundtrip_requires_owner_token_for_approval() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wa").join("daemon.sock");
        let listener = DaemonListener {
            listener: Listener::bind(&path).unwrap(),
            owner_token: "owner".into(),
        };
        let approval = Request::Decide {
            id: "42".into(),
            send: true,
        };
        let expected = approval.clone();
        let worker = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            for request in [Some(Request::Chats), None, Some(expected)] {
                let mut conn = loop {
                    match listener.accept() {
                        Ok(conn) => break conn,
                        Err(error)
                            if error.kind() == io::ErrorKind::WouldBlock
                                && std::time::Instant::now() < deadline =>
                        {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(error) => panic!("{error}"),
                    }
                };
                let response = match request {
                    Some(request) => {
                        assert_eq!(conn.read_request().unwrap(), request);
                        Response::Ok {
                            data: serde_json::json!(["123@g.us"]),
                        }
                    }
                    None => {
                        assert_eq!(
                            conn.read_request().unwrap_err().kind(),
                            io::ErrorKind::PermissionDenied
                        );
                        Response::Error {
                            message: "owner authorization required".into(),
                        }
                    }
                };
                conn.respond(response).unwrap();
            }
        });
        assert_eq!(
            request_at::<Vec<String>>(&path, Request::Chats, None).unwrap(),
            ["123@g.us"]
        );
        let error = request_at::<Value>(&path, approval.clone(), None).unwrap_err();
        assert_eq!(error.to_string(), "owner authorization required");
        assert!(request_at::<Value>(&path, approval, Some("owner".into())).is_ok());
        worker.join().unwrap();
    }

    #[test]
    fn only_query_and_send_requests_are_agent_commands() {
        for command in [
            Request::Pair { phone: None },
            Request::Allow {
                chat: "123@g.us".into(),
            },
            Request::Disallow {
                chat: "123@g.us".into(),
            },
            Request::Pending,
            Request::Decide {
                id: "42".into(),
                send: true,
            },
            Request::AcceptPrivacy,
        ] {
            assert!(owner_command(&command));
            assert_eq!(
                request::<Value>(command).unwrap_err().kind(),
                io::ErrorKind::PermissionDenied
            );
        }
        assert!(!owner_command(&Request::Send {
            chat: "123@g.us".into(),
            text: "hello".into()
        }));
    }

    #[test]
    fn frames_must_end_with_newline_within_limit() {
        assert!(read_frame::<Value>(&mut &b"{}"[..], 16).is_err());
        assert!(read_frame::<Value>(&mut &b"{}\n"[..], 2).is_err());
    }
}
