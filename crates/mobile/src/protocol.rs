use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, BufRead, Write};

pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_LINE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "body", rename_all = "snake_case")]
pub enum Event {
    Snapshot {
        workspaces: Vec<Workspace>,
    },
    Permission {
        request: PermissionRequest,
    },
    Question {
        request: QuestionRequest,
    },
    Plan {
        request: PlanRequest,
    },
    TurnFinished {
        agent_id: String,
        result: String,
    },
    AgentMessage {
        agent_id: String,
        role: String,
        text: String,
    },
    BrowserFrame {
        frame: BrowserFrame,
    },
    Pong {
        nonce: String,
    },
    RequestCleared {
        request_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub agents: Vec<Agent>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub state: AgentState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Working,
    NeedsYou,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub request_id: String,
    pub agent_id: String,
    pub tool: String,
    pub input: Value,
    pub description: Option<String>,
    pub always_rule: Option<String>,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionRequest {
    pub request_id: String,
    pub agent_id: String,
    pub prompt: String,
    pub details: Value,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanRequest {
    pub request_id: String,
    pub agent_id: String,
    pub plan: String,
    pub details: Value,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserFrame {
    pub agent_id: String,
    pub sequence: u64,
    pub mime: String,
    /// Encoded in JSON as a byte array; transports may wrap the same payload in binary frames.
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "body", rename_all = "snake_case")]
pub enum Command {
    PermissionDecision {
        request_id: String,
        decision: PermissionDecision,
    },
    AnswerQuestion {
        request_id: String,
        answer: Value,
    },
    PlanDecision {
        request_id: String,
        decision: PlanDecision,
    },
    ChatMessage {
        agent_id: String,
        text: String,
    },
    TerminalInput {
        agent_id: String,
        text: String,
        enter: bool,
    },
    SubscribeFrames {
        agent_id: String,
        max_fps: u8,
        quality: u8,
    },
    UnsubscribeFrames {
        agent_id: String,
    },
    Ping {
        nonce: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    Approve,
    Deny,
    AlwaysAllow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "body", rename_all = "snake_case")]
pub enum PlanDecision {
    Approve,
    Adjust { text: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "direction", content = "message", rename_all = "snake_case")]
pub enum MobileMessage {
    Event(Event),
    Command(Command),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub version: u16,
    #[serde(flatten)]
    pub message: MobileMessage,
}

pub fn is_valid_command(command: &Command) -> bool {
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
            decision: PlanDecision::Adjust { text },
        } => valid_id(request_id) && text.len() <= MAX_TEXT_BYTES,
        Command::PlanDecision { request_id, .. } | Command::PermissionDecision { request_id, .. } => {
            valid_id(request_id)
        }
        Command::SubscribeFrames { agent_id, max_fps, quality } => {
            valid_id(agent_id) && (1..=30).contains(max_fps) && (1..=100).contains(quality)
        }
        Command::UnsubscribeFrames { agent_id } => valid_id(agent_id),
        Command::Ping { nonce } => nonce.len() <= 128,
    }
}

/// Reads a bounded, newline-terminated frame without consuming bytes from the next line.
pub async fn read_async_frame(
    reader: &mut (impl tokio::io::AsyncBufRead + Unpin),
) -> Result<Option<Frame>, ProtocolError> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt};

    let mut line = String::new();
    let read = reader.take(MAX_LINE_BYTES as u64 + 1).read_line(&mut line).await?;
    if read == 0 {
        return Ok(None);
    }
    if read > MAX_LINE_BYTES {
        return Err(ProtocolError::LineTooLarge);
    }
    if !line.ends_with('\n') {
        return Err(ProtocolError::Io(io::ErrorKind::UnexpectedEof.into()));
    }
    decode_line(&line).map(Some)
}

pub fn encode_line(message: MobileMessage) -> Result<String, serde_json::Error> {
    let frame = Frame {
        version: PROTOCOL_VERSION,
        message,
    };
    serde_json::to_string(&frame).map(|line| format!("{line}\n"))
}

pub fn decode_line(line: &str) -> Result<Frame, ProtocolError> {
    let frame: Frame = serde_json::from_str(line.trim_end_matches(['\r', '\n']))?;
    if frame.version != PROTOCOL_VERSION {
        return Err(ProtocolError::UnsupportedVersion(frame.version));
    }
    Ok(frame)
}

/// Reads one bounded JSON-lines frame from a stream-oriented transport.
pub fn read_frame(reader: &mut impl BufRead) -> Result<Option<Frame>, ProtocolError> {
    let mut line = String::new();
    let read = io::Read::take(reader, MAX_LINE_BYTES as u64 + 1).read_line(&mut line)?;
    if read == 0 {
        return Ok(None);
    }
    if read > MAX_LINE_BYTES {
        return Err(ProtocolError::LineTooLarge);
    }
    decode_line(&line).map(Some)
}

pub fn write_message(writer: &mut impl Write, message: MobileMessage) -> io::Result<()> {
    let line = encode_line(message).map_err(io::Error::other)?;
    writer.write_all(line.as_bytes())
}

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("invalid mobile JSON line: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported mobile protocol version: {0}")]
    UnsupportedVersion(u16),
    #[error("mobile JSON line exceeds size limit")]
    LineTooLarge,
    #[error("mobile transport read failed: {0}")]
    Io(#[from] io::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_message_round_trips_with_version() {
        let message = MobileMessage::Event(Event::BrowserFrame {
            frame: BrowserFrame {
                agent_id: "a1".into(),
                sequence: 7,
                mime: "image/jpeg".into(),
                bytes: vec![0, 1, 255],
                width: 12,
                height: 8,
            },
        });
        let encoded = encode_line(message.clone()).unwrap();
        let decoded = decode_line(&encoded).unwrap();
        assert_eq!(decoded.version, PROTOCOL_VERSION);
        assert_eq!(decoded.message, message);
    }

    #[test]
    fn rejects_unknown_protocol_version() {
        let error = decode_line(
            r#"{"version":9,"direction":"command","message":{"kind":"ping","body":{"nonce":"x"}}}"#,
        );
        assert!(matches!(error, Err(ProtocolError::UnsupportedVersion(9))));
    }

    #[test]
    fn frame_reader_stops_at_newline_and_eof() {
        let mut input = std::io::Cursor::new(b"{\"version\":1,\"direction\":\"command\",\"message\":{\"kind\":\"ping\",\"body\":{\"nonce\":\"n\"}}}\n".to_vec());
        assert!(read_frame(&mut input).unwrap().is_some());
        assert!(read_frame(&mut input).unwrap().is_none());
    }

    #[test]
    fn frame_reader_rejects_oversized_lines_without_reading_the_rest() {
        let mut input = std::io::Cursor::new(vec![b' '; MAX_LINE_BYTES + 2]);
        assert!(matches!(
            read_frame(&mut input),
            Err(ProtocolError::LineTooLarge)
        ));
        assert_eq!(input.position(), MAX_LINE_BYTES as u64 + 1);
    }
}
