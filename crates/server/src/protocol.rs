use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Weak,
    },
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use subtle::ConstantTimeEq;

use crate::{
    pty::{self, Event, Session},
    server::Sessions,
    transport::{Accepted, LocalStream},
};

pub(crate) const VERSION: u32 = 2;
// RPC de leitura leva base64 de arquivos de até 8 MiB.
const MAX_FRAME: usize = 12 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_GIT_ARGS: usize = 64;
const MAX_GIT_ARG_BYTES: usize = 4096;
const MAX_GIT_OUTPUT: usize = 1024 * 1024;
const OUTPUT_CHUNK: usize = 16 * 1024;
const OUTPUT_WINDOW: usize = 256 * 1024;

#[derive(Deserialize)]
#[serde(tag = "t")]
enum Request {
    #[serde(rename = "hello")]
    Hello {
        v: u32,
        client: String,
        #[serde(default)]
        tok: Option<String>,
        #[serde(default)]
        loc: bool,
    },
    #[serde(rename = "pty.open")]
    Open {
        #[serde(flatten)]
        spec: pty::Open,
    },
    #[serde(rename = "pty.list")]
    List,
    #[serde(rename = "pty.attach")]
    Attach {
        id: String,
        #[serde(default)]
        from: u64,
    },
    #[serde(rename = "pty.detach")]
    Detach { id: String },
    #[serde(rename = "pty.input")]
    Input { id: String, d: String },
    #[serde(rename = "pty.ack")]
    Ack { id: String, n: usize },
    #[serde(rename = "pty.resize")]
    Resize { id: String, rows: u16, cols: u16 },
    #[serde(rename = "pty.kill")]
    Kill { id: String },
    #[serde(rename = "rpc")]
    Rpc {
        rid: i64,
        method: String,
        #[serde(default)]
        params: serde_json::Map<String, Value>,
    },
    #[serde(other)]
    Unknown,
}

struct Attachment {
    session: Weak<Session>,
    next: u64,
    credit: usize,
}

pub(crate) fn connect(
    accepted: Accepted,
    sessions: &Sessions,
    stop: &AtomicBool,
) -> io::Result<()> {
    let expected_token = accepted.token;
    let mut stream = accepted.stream;
    stream.set_timeouts(
        Some(Duration::from_millis(12)),
        Some(Duration::from_secs(1)),
    )?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut attachments = HashMap::new();
    let mut frame = Vec::new();
    let handshake_by = Instant::now() + Duration::from_secs(5);
    let mut handshaken = false;
    let mut local_client = false;
    while !stop.load(Ordering::Acquire) {
        if !handshaken && Instant::now() >= handshake_by {
            return Ok(());
        }
        pump(&mut stream, &mut attachments)?;
        match read_frame(&mut reader, &mut frame) {
            Ok(Frame::Closed) => return Ok(()),
            Ok(Frame::Waiting) => continue,
            Ok(Frame::Ready) => {}
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                return send(&mut stream, json!({"t":"err","code":"frame_too_large"}));
            }
            Err(error) => return Err(error),
        }
        let parsed: Result<Value, _> = serde_json::from_slice(&frame);
        frame.clear();
        let parsed = match parsed {
            Ok(value) => value,
            Err(_) => Value::Null,
        };
        let rid = parsed.get("rid").and_then(Value::as_i64);
        let id = parsed
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| id.len() <= 36)
            .map(str::to_owned);
        let valid_rid = parsed.get("rid").is_none_or(|r| r.is_null() || r.is_i64());
        let request = serde_json::from_value::<Request>(parsed);
        if !handshaken {
            match request {
                Ok(Request::Hello {
                    v: VERSION,
                    client,
                    tok,
                    loc,
                }) if !client.is_empty() && client.len() <= 256 => {
                    if let Some(expected) = expected_token.as_deref() {
                        if !tok.as_deref().is_some_and(|actual| {
                            actual.len() == expected.len() && tokens_equal(expected, actual)
                        }) {
                            send(&mut stream, json!({"t":"err","code":"invalid_token"}))?;
                            return Ok(());
                        }
                    }
                    let exe = std::env::current_exe()
                        .ok()
                        .map(|path| path.to_string_lossy().into_owned());
                    send(
                        &mut stream,
                        json!({
                            "t":"hello.ack", "v":VERSION, "server":env!("CARGO_PKG_VERSION"),
                            "pid":std::process::id(), "exe":exe
                        }),
                    )?;
                    local_client = loc;
                    handshaken = true;
                }
                Ok(Request::Hello { v, .. }) if v != VERSION => {
                    return send(
                        &mut stream,
                        json!({"t":"err","code":"version_mismatch",
                        "detail":format!("server={VERSION} client={v}")}),
                    );
                }
                _ => return send(&mut stream, json!({"t":"err","code":"handshake_required"})),
            }
            continue;
        }
        let response = match request {
            Ok(request) if valid_rid => {
                dispatch(request, rid, sessions, &mut attachments, local_client)
            }
            _ => Err(Failure::code("bad_message")),
        };
        match response {
            Ok(Some(response)) => send(&mut stream, response)?,
            Ok(None) => {}
            Err(failure) => {
                let mut response = json!({"t":"err", "code":failure.code});
                if let Some(detail) = failure.detail {
                    if let Some(object) = response.as_object_mut() {
                        object.insert("detail".into(), json!(detail));
                    }
                }
                if let Some(id) = id {
                    if let Some(object) = response.as_object_mut() {
                        object.insert("id".into(), json!(id));
                    }
                }
                send(&mut stream, correlated(response, rid))?;
            }
        }
    }
    Ok(())
}

fn dispatch(
    request: Request,
    rid: Option<i64>,
    sessions: &Sessions,
    attachments: &mut HashMap<String, Attachment>,
    local_client: bool,
) -> Result<Option<Value>, Failure> {
    let find = |id: &str| {
        sessions
            .with_sessions(|sessions| sessions.iter().find(|session| session.id == id).cloned())
            .ok_or_else(|| Failure::code("session_not_found"))
    };
    match request {
        Request::Open { spec } => {
            let session = sessions
                .open(spec, local_client)
                .map_err(|error| Failure::io("spawn_failed", error))?;
            Ok(Some(correlated(
                json!({"t":"pty.opened","id":session.id,"pid":session.pid}),
                rid,
            )))
        }
        Request::List => {
            let list = sessions.with_sessions(|sessions| {
                sessions
                    .iter()
                    .map(|session| session.info())
                    .collect::<Vec<_>>()
            });
            Ok(Some(correlated(
                json!({"t":"pty.sessions","sessions":list}),
                rid,
            )))
        }
        Request::Attach { id, from } => {
            let session = find(&id)?;
            if !session.has_offset(from) {
                return Err(Failure::code("invalid_offset"));
            }
            attachments.insert(
                id,
                Attachment {
                    session: Arc::downgrade(&session),
                    next: from,
                    credit: OUTPUT_WINDOW,
                },
            );
            Ok(None)
        }
        Request::Detach { id } => {
            attachments.remove(&id);
            Ok(None)
        }
        Request::Input { id, d } => {
            if d.len() > MAX_INPUT_ENCODED {
                return Err(Failure::code("input_too_large"));
            }
            let bytes = STANDARD
                .decode(d)
                .map_err(|_| Failure::code("bad_message"))?;
            if bytes.len() > pty::MAX_INPUT_BYTES {
                return Err(Failure::code("input_too_large"));
            }
            if !bytes.is_empty() {
                find(&id)?
                    .input(bytes)
                    .map_err(|error| Failure::io("input_failed", error))?;
            }
            Ok(None)
        }
        Request::Ack { id, n } => {
            if let Some(attachment) = attachments.get_mut(&id) {
                attachment.credit = attachment.credit.saturating_add(n).min(OUTPUT_WINDOW);
            }
            Ok(None)
        }
        Request::Resize { id, rows, cols } => {
            let size =
                pty::dimensions(rows, cols).map_err(|error| Failure::io("invalid_size", error))?;
            find(&id)?
                .resize(size)
                .map_err(|error| Failure::io("resize_failed", error))?;
            Ok(None)
        }
        Request::Kill { id } => {
            attachments.remove(&id);
            if !sessions.kill(&id) {
                return Err(Failure::code("session_not_found"));
            }
            Ok(None)
        }
        Request::Rpc {
            rid,
            method,
            params,
        } => {
            let result = rpc(&method, &params);
            Ok(Some(match result {
                Ok(data) => json!({"t":"rpc.res","rid":rid,"ok":true,"data":data}),
                Err(failure) => json!({"t":"rpc.res","rid":rid,"ok":false,
                    "code":failure.code,"detail":failure.detail}),
            }))
        }
        Request::Unknown => Ok(None),
        Request::Hello { .. } => Err(Failure::code("bad_message")),
    }
}

fn rpc(method: &str, params: &serde_json::Map<String, Value>) -> Result<Value, Failure> {
    let path = |key: &str| -> Result<PathBuf, Failure> {
        let raw = params
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| Failure::code("bad_message"))?;
        validate_path(raw).map_err(|_| Failure::code("invalid_path"))
    };
    match method {
        "fs.list" => {
            let directory = path("path")?;
            let entries = std::fs::read_dir(directory).map_err(|e| Failure::io("fs_error", e))?;
            let mut output = Vec::new();
            for entry in entries {
                let entry = entry.map_err(|e| Failure::io("fs_error", e))?;
                let meta = entry.metadata().map_err(|e| Failure::io("fs_error", e))?;
                let name = entry.file_name().to_string_lossy().into_owned();
                output.push(json!({"name":name,"dir":meta.is_dir(),"size":meta.len()}));
                if output.len() > 10000 {
                    return Err(Failure::code("too_many_entries"));
                }
            }
            Ok(json!({"entries":output}))
        }
        "fs.stat" => {
            let metadata =
                std::fs::symlink_metadata(path("path")?).map_err(|e| Failure::io("fs_error", e))?;
            Ok(
                json!({"dir":metadata.is_dir(),"file":metadata.is_file(),"symlink":metadata.file_type().is_symlink(),"size":metadata.len()}),
            )
        }
        "fs.read" => {
            let path = path("path")?;
            let max = params
                .get("max")
                .and_then(Value::as_u64)
                .unwrap_or(MAX_FILE_BYTES)
                .min(MAX_FILE_BYTES);
            let metadata = std::fs::metadata(&path).map_err(|e| Failure::io("fs_error", e))?;
            if !metadata.is_file() {
                return Err(Failure::code("not_a_file"));
            }
            if exceeds_file_limit(metadata.len(), max) {
                return Err(Failure::code("too_large"));
            }
            let bytes = std::fs::read(path).map_err(|e| Failure::io("fs_error", e))?;
            if exceeds_file_limit(bytes.len() as u64, max) {
                return Err(Failure::code("too_large"));
            }
            Ok(json!({"b64":STANDARD.encode(bytes)}))
        }
        "fs.write" => {
            let path = path("path")?;
            let encoded = params
                .get("b64")
                .and_then(Value::as_str)
                .ok_or_else(|| Failure::code("bad_message"))?;
            if encoded_file_too_large(encoded.len()) {
                return Err(Failure::code("too_large"));
            }
            let bytes = STANDARD
                .decode(encoded)
                .map_err(|_| Failure::code("bad_message"))?;
            if exceeds_file_limit(bytes.len() as u64, MAX_FILE_BYTES) {
                return Err(Failure::code("too_large"));
            }
            std::fs::write(path, bytes).map_err(|e| Failure::io("fs_error", e))?;
            Ok(Value::Null)
        }
        "fs.create" => {
            let path = path("path")?;
            match params.get("dir").and_then(Value::as_bool).unwrap_or(false) {
                true => std::fs::create_dir(path),
                false => std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .map(|_| ()),
            }
            .map_err(|e| Failure::io("fs_error", e))?;
            Ok(Value::Null)
        }
        "fs.rename" | "fs.move" => {
            let from = path("from")?;
            let to = path("to")?;
            if std::fs::symlink_metadata(&to).is_ok() {
                return Err(Failure::code("already_exists"));
            }
            std::fs::rename(from, to).map_err(|e| Failure::io("fs_error", e))?;
            Ok(Value::Null)
        }
        "fs.delete" => {
            let path = path("path")?;
            let meta = std::fs::symlink_metadata(&path).map_err(|e| Failure::io("fs_error", e))?;
            if meta.is_dir() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            }
            .map_err(|e| Failure::io("fs_error", e))?;
            Ok(Value::Null)
        }
        "git.run" | "proc.run" => run_command(method, params),
        _ => Err(Failure::code("unsupported_method")),
    }
}

fn exceeds_file_limit(size: u64, requested_max: u64) -> bool {
    size > requested_max.min(MAX_FILE_BYTES)
}

fn encoded_file_too_large(encoded_len: usize) -> bool {
    encoded_len > MAX_FILE_BYTES as usize * 4 / 3 + 4
}

fn validate_path(raw: &str) -> Result<PathBuf, ()> {
    let path = Path::new(raw);
    if raw.is_empty()
        || raw.len() > 4096
        || raw.chars().any(char::is_control)
        || !path.is_absolute()
    {
        return Err(());
    }
    Ok(path.to_path_buf())
}

fn run_command(method: &str, params: &serde_json::Map<String, Value>) -> Result<Value, Failure> {
    let (program, cwd, args) = if method == "git.run" {
        let cwd = params
            .get("repo")
            .and_then(Value::as_str)
            .ok_or_else(|| Failure::code("bad_message"))?;
        (
            "git",
            validate_path(cwd).map_err(|_| Failure::code("invalid_path"))?,
            params.get("args"),
        )
    } else {
        let cwd = params
            .get("cwd")
            .and_then(Value::as_str)
            .ok_or_else(|| Failure::code("bad_message"))?;
        let program = params
            .get("cmd")
            .and_then(Value::as_str)
            .ok_or_else(|| Failure::code("bad_message"))?;
        if program.is_empty()
            || program.len() > MAX_GIT_ARG_BYTES
            || program.chars().any(char::is_control)
        {
            return Err(Failure::code("bad_message"));
        }
        (
            program,
            validate_path(cwd).map_err(|_| Failure::code("invalid_path"))?,
            params.get("args"),
        )
    };
    let args = args
        .and_then(Value::as_array)
        .ok_or_else(|| Failure::code("bad_message"))?;
    if args.len() > MAX_GIT_ARGS
        || args.iter().any(|a| {
            a.as_str()
                .is_none_or(|s| s.len() > MAX_GIT_ARG_BYTES || s.chars().any(char::is_control))
        })
    {
        return Err(Failure::code("bad_message"));
    }
    let output = Command::new(program)
        .args(args.iter().filter_map(Value::as_str))
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Failure::io("command_failed", e))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Ok(
        json!({"code":output.status.code().unwrap_or(-1),"stdout":truncate_output(&stdout),"stderr":truncate_output(&stderr)}),
    )
}

fn truncate_output(text: &str) -> String {
    let mut end = text.len().min(MAX_GIT_OUTPUT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or_default().to_owned()
}

const MAX_INPUT_ENCODED: usize = pty::MAX_INPUT_BYTES.div_ceil(3) * 4;

fn pump(stream: &mut LocalStream, attachments: &mut HashMap<String, Attachment>) -> io::Result<()> {
    let mut result = Ok(());
    attachments.retain(|id, attachment| {
        if result.is_err() {
            return false;
        }
        // Bounded work per terminal leaves space for keyboard, resize and acknowledgments.
        let Some(session) = attachment.session.upgrade() else {
            result = send(
                stream,
                json!({"t":"err","code":"session_not_found","id":id}),
            );
            return false;
        };
        let limit = if session.flow {
            OUTPUT_CHUNK.min(attachment.credit)
        } else {
            OUTPUT_CHUNK
        };
        match session.event(attachment.next, limit) {
            Some(Event::Output(offset, bytes)) => {
                attachment.next = offset + bytes.len() as u64;
                attachment.credit = attachment.credit.saturating_sub(bytes.len());
                result = send(
                    stream,
                    json!({"t":"pty.output","id":id,"off":offset,
                    "d":STANDARD.encode(bytes)}),
                );
                true
            }
            Some(Event::Exit(code)) => {
                result = send(stream, json!({"t":"pty.exited","id":id,"code":code}));
                false
            }
            None => true,
        }
    });
    result
}

struct Failure {
    code: &'static str,
    detail: Option<String>,
}

impl Failure {
    fn code(code: &'static str) -> Self {
        Self { code, detail: None }
    }

    fn io(code: &'static str, error: io::Error) -> Self {
        let mut detail = error.to_string();
        if let Some((boundary, _)) = detail.char_indices().find(|(index, _)| *index >= 1024) {
            detail.truncate(boundary);
        }
        Self {
            code,
            detail: Some(detail),
        }
    }
}

fn correlated(mut response: Value, rid: Option<i64>) -> Value {
    if let Some(rid) = rid {
        if let Some(object) = response.as_object_mut() {
            object.insert("rid".into(), json!(rid));
        }
    }
    response
}

enum Frame {
    Closed,
    Ready,
    Waiting,
}

fn read_frame(reader: &mut impl BufRead, partial: &mut Vec<u8>) -> io::Result<Frame> {
    loop {
        let buffer = match reader.fill_buf() {
            Ok([]) => return Ok(Frame::Closed),
            Ok(buffer) => buffer,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(Frame::Waiting)
            }
            Err(error) => return Err(error),
        };
        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let end = match newline {
            Some(index) => index,
            None => buffer.len(),
        };
        if partial.len() + end > MAX_FRAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "frame too large",
            ));
        }
        let Some(frame_bytes) = buffer.get(..end) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid frame boundary",
            ));
        };
        partial.extend_from_slice(frame_bytes);
        reader.consume(end + usize::from(newline.is_some()));
        if newline.is_some() {
            return Ok(Frame::Ready);
        }
    }
}

fn send(stream: &mut LocalStream, message: Value) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(&message)?;
    bytes.push(b'\n');
    stream.write_all(&bytes)
}

fn tokens_equal(expected: &str, actual: &str) -> bool {
    expected.as_bytes().ct_eq(actual.as_bytes()).into()
}

#[cfg(test)]
mod auth_tests {
    use super::{
        encoded_file_too_large, exceeds_file_limit, rpc, run_command, tokens_equal, validate_path,
        Request, MAX_FILE_BYTES,
    };
    use serde_json::{json, Map, Value};

    #[test]
    fn token_comparison_accepts_only_exact_token() {
        let token = "ab".repeat(32);
        assert!(tokens_equal(&token, &token));
        assert!(!tokens_equal(&token, &"ac".repeat(32)));
        assert!(!tokens_equal(&token, "short"));
    }

    #[test]
    fn rpc_path_requires_absolute_path_without_controls_or_oversize() {
        assert!(validate_path("relative/file").is_err());
        assert!(validate_path("/tmp/ok\nfile").is_err());
        assert!(validate_path(&format!("/{}", "a".repeat(4096))).is_err());
        assert!(validate_path(&std::env::temp_dir().to_string_lossy()).is_ok());
    }

    #[test]
    fn rpc_file_read_honors_requested_limit_and_write_rejects_bad_base64() {
        let mut params = Map::new();
        params.insert(
            "path".into(),
            json!(std::env::temp_dir().to_string_lossy().to_string()),
        );
        params.insert("max".into(), json!(0));
        assert_eq!(
            rpc("fs.read", &params).err().map(|e| e.code),
            Some("not_a_file")
        );
        params.insert("b64".into(), json!("not base64!"));
        assert_eq!(
            rpc("fs.write", &params).err().map(|e| e.code),
            Some("bad_message")
        );
        assert_eq!(MAX_FILE_BYTES, 8 * 1024 * 1024);
        assert!(!exceeds_file_limit(MAX_FILE_BYTES, MAX_FILE_BYTES));
        assert!(exceeds_file_limit(MAX_FILE_BYTES + 1, MAX_FILE_BYTES));
        assert!(encoded_file_too_large(MAX_FILE_BYTES as usize * 4 / 3 + 5));
    }

    #[test]
    fn rpc_serialization_uses_flutter_envelope_and_reports_unknown_method() {
        let params = Map::<String, Value>::new();
        let failure = rpc("fs.future", &params).expect_err("unknown RPC must be rejected");
        let encoded = serde_json::to_value(json!({
            "t":"rpc.res", "rid":7, "ok":false, "code":failure.code, "detail":failure.detail
        }))
        .expect("valid JSON response");
        assert_eq!(encoded.get("t").and_then(Value::as_str), Some("rpc.res"));
        assert_eq!(
            encoded.get("code").and_then(Value::as_str),
            Some("unsupported_method")
        );
    }

    #[test]
    fn rpc_request_deserializes_flutter_method_and_params_envelope() {
        let request = serde_json::from_value::<Request>(json!({
            "t":"rpc", "rid":4, "method":"fs.list", "params":{"path":"/tmp"}
        }));
        assert!(matches!(request, Ok(Request::Rpc { rid: 4, method, .. }) if method == "fs.list"));
    }

    #[test]
    fn git_command_rejects_argument_count_and_control_bytes() {
        let mut params = Map::new();
        params.insert(
            "repo".into(),
            json!(std::env::temp_dir().to_string_lossy().to_string()),
        );
        params.insert("args".into(), json!(vec!["status"; 65]));
        assert_eq!(
            run_command("git.run", &params).err().map(|e| e.code),
            Some("bad_message")
        );
        params.insert("args".into(), json!(["status\n--all"]));
        assert_eq!(
            run_command("git.run", &params).err().map(|e| e.code),
            Some("bad_message")
        );
    }
}
