use std::{
    collections::{HashSet, VecDeque},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use gsh_mobile::FramePacer;
use serde_json::{json, Value};
use thiserror::Error;
use tungstenite::{
    client::IntoClientRequest,
    http::{header::AUTHORIZATION, Request},
    stream::MaybeTlsStream,
    Message, WebSocket,
};

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("{0}")]
    Message(String),
    #[error("CDP error: {0}")]
    Cdp(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("WebSocket error: {0}")]
    Ws(#[source] Box<tungstenite::Error>),
}
impl From<tungstenite::Error> for BrowserError {
    fn from(error: tungstenite::Error) -> Self {
        Self::Ws(Box::new(error))
    }
}
pub struct Cdp {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    id: u64,
    screencast_started: Instant,
    frame_pacer: Option<FramePacer>,
    frames: VecDeque<Value>,
    allow_localhost_sessions: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreencastFrame {
    pub sequence: u64,
    pub mime: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub page_url: Option<String>,
    pub page_title: Option<String>,
}
impl Cdp {
    pub fn connect(url: &str, token: &str) -> Result<Self, BrowserError> {
        let (ws, _) = tungstenite::connect(authenticated_request(url, token)?)?;
        if let MaybeTlsStream::Plain(stream) = ws.get_ref() {
            stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        }
        Ok(Self::from_websocket(ws))
    }

    pub(crate) fn connect_local(
        url: &str,
        token: &str,
        timeout: Duration,
    ) -> Result<Self, BrowserError> {
        let request = authenticated_request(url, token)?;
        let uri = request.uri();
        let port = uri
            .port_u16()
            .filter(|_| uri.scheme_str() == Some("ws") && uri.host() == Some("127.0.0.1"))
            .ok_or_else(|| BrowserError::Message("invalid local CDP endpoint".into()))?;
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let stream = TcpStream::connect_timeout(&addr, timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        let (ws, _) = tungstenite::client(request, MaybeTlsStream::Plain(stream))
            .map_err(|error| BrowserError::Message(error.to_string()))?;
        Ok(Self::from_websocket(ws))
    }

    fn from_websocket(ws: WebSocket<MaybeTlsStream<TcpStream>>) -> Self {
        Self {
            ws,
            id: 0,
            screencast_started: Instant::now(),
            frame_pacer: None,
            frames: VecDeque::new(),
            allow_localhost_sessions: HashSet::new(),
        }
    }

    pub fn allow_localhost_for_session(&mut self, session: &str, allow: bool) {
        if allow {
            self.allow_localhost_sessions.insert(session.to_owned());
        } else {
            self.allow_localhost_sessions.remove(session);
        }
    }

    pub(crate) fn poll_paused_requests(&mut self) -> Result<(), BrowserError> {
        if let MaybeTlsStream::Plain(stream) = self.ws.get_mut() {
            stream.set_read_timeout(Some(Duration::from_millis(1)))?;
        }
        let result = loop {
            match self.ws.read() {
                Ok(Message::Text(text)) => {
                    let value: Value = serde_json::from_str(&text)?;
                    handle_paused_request(self, &value)?;
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    break Ok(())
                }
                Err(error) => break Err(error.into()),
            }
        };
        if let MaybeTlsStream::Plain(stream) = self.ws.get_mut() {
            stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        }
        result
    }

    fn send(
        &mut self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<u64, BrowserError> {
        self.id += 1;
        let id = self.id;
        let mut msg = json!({"id":id,"method":method,"params":params});
        if let (Some(session), Some(map)) = (session, msg.as_object_mut()) {
            map.insert("sessionId".to_owned(), json!(session));
        }
        self.ws.send(Message::Text(msg.to_string().into()))?;
        Ok(id)
    }

    pub fn call(
        &mut self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value, BrowserError> {
        let id = self.send(method, params, session)?;
        loop {
            let Message::Text(text) = self.ws.read()? else {
                continue;
            };
            let mut value: Value = serde_json::from_str(&text)?;
            if handle_paused_request(self, &value)? {
                continue;
            }
            if value.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(error) = value.get("error") {
                    return Err(BrowserError::Cdp(error.to_string()));
                }
                return Ok(value
                    .get_mut("result")
                    .map(Value::take)
                    .unwrap_or(Value::Null));
            }
            if is_screencast_frame(&value) {
                self.ack_frame(&value, session)?;
                if self.frames.len() >= 2 {
                    self.frames.pop_front();
                }
                self.frames.push_back(value);
            }
        }
    }

    fn ack_frame(&mut self, value: &Value, session: Option<&str>) -> Result<(), BrowserError> {
        let ack = value
            .get("params")
            .and_then(|params| params.get("sessionId"))
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                BrowserError::Message("missing screencast frame acknowledgement ID".into())
            })?;
        let session = value.get("sessionId").and_then(Value::as_str).or(session);
        self.send("Page.screencastFrameAck", json!({"sessionId":ack}), session)?;
        Ok(())
    }

    /// Starts Page-domain screencast. CDP's `everyNthFrame` maps its nominal
    /// 60 Hz source to a bounded frame rate; quality is the JPEG quality 1-100.
    pub fn start_screencast(
        &mut self,
        session: Option<&str>,
        max_fps: u8,
        quality: u8,
    ) -> Result<(), BrowserError> {
        let fps = max_fps.clamp(1, 30);
        let quality = quality.clamp(1, 100);
        let every_nth_frame = u8::try_from(60_u16.div_ceil(u16::from(fps)))
            .map_err(|_| BrowserError::Message("invalid screencast frame rate".into()))?;
        self.call(
            "Page.startScreencast",
            json!({
                "format": "jpeg",
                "quality": quality,
                "everyNthFrame": every_nth_frame
            }),
            session,
        )?;
        self.screencast_started = Instant::now();
        self.frame_pacer = FramePacer::new(fps).ok();
        Ok(())
    }

    /// Reads the next screencast event and acknowledges its frame promptly.
    pub fn read_screencast_frame(
        &mut self,
        session: Option<&str>,
    ) -> Result<ScreencastFrame, BrowserError> {
        if let Some(frame) = self.frames.pop_front() {
            return decode_screencast(frame);
        }
        loop {
            let Message::Text(text) = self.ws.read()? else {
                continue;
            };
            let value: Value = serde_json::from_str(&text)?;
            if handle_paused_request(self, &value)? {
                continue;
            }
            if let Some(session) = session {
                let detached = value.get("method").and_then(Value::as_str)
                    == Some("Target.detachedFromTarget")
                    && value
                        .get("params")
                        .and_then(|params| params.get("sessionId"))
                        .and_then(Value::as_str)
                        == Some(session);
                if detached {
                    return Err(BrowserError::Message("browser page detached".into()));
                }
            }
            if is_screencast_frame(&value) {
                self.ack_frame(&value, session)?;
                return decode_screencast(value);
            }
        }
    }

    /// Drains and acknowledges every CDP frame while returning frames only at
    /// the requested maximum cadence.
    pub fn read_paced_screencast_frame(
        &mut self,
        session: Option<&str>,
    ) -> Result<ScreencastFrame, BrowserError> {
        loop {
            let frame = self.read_screencast_frame(session)?;
            let elapsed = self.screencast_started.elapsed().as_millis();
            let now_ms = u64::try_from(elapsed).unwrap_or(u64::MAX);
            if self
                .frame_pacer
                .as_mut()
                .is_none_or(|pacer| pacer.should_send(now_ms))
            {
                return Ok(frame);
            }
        }
    }

    pub fn stop_screencast(&mut self, session: Option<&str>) -> Result<(), BrowserError> {
        self.call("Page.stopScreencast", json!({}), session)?;
        self.frame_pacer = None;
        self.frames.clear();
        Ok(())
    }
}

fn handle_paused_request(cdp: &mut Cdp, value: &Value) -> Result<bool, BrowserError> {
    if value.get("method").and_then(Value::as_str) != Some("Fetch.requestPaused") {
        return Ok(false);
    }
    let params = &value["params"];
    let request_id = params["requestId"]
        .as_str()
        .ok_or_else(|| BrowserError::Message("missing intercepted request ID".into()))?;
    let session = value["sessionId"].as_str();
    let url = params["request"]["url"].as_str().unwrap_or_default();
    let allow_localhost = value["sessionId"]
        .as_str()
        .is_some_and(|session| cdp.allow_localhost_sessions.contains(session));
    let validation = if allow_localhost {
        crate::url::validate_user_request_url(url)
    } else {
        crate::url::validate_request_url(url)
    };
    let (method, body) = if validation.is_ok() {
        ("Fetch.continueRequest", json!({"requestId":request_id}))
    } else {
        (
            "Fetch.failRequest",
            json!({"requestId":request_id,"errorReason":"BlockedByClient"}),
        )
    };
    cdp.send(method, body, session)?;
    Ok(true)
}

fn authenticated_request(url: &str, token: &str) -> Result<Request<()>, BrowserError> {
    let mut request = url.into_client_request()?;
    if !token.is_empty() {
        request.headers_mut().insert(
            AUTHORIZATION,
            format!("Bearer {token}")
                .parse()
                .map_err(|_| BrowserError::Message("invalid CDP authorization header".into()))?,
        );
    }
    Ok(request)
}

fn is_screencast_frame(value: &Value) -> bool {
    value.get("method").and_then(Value::as_str) == Some("Page.screencastFrame")
}

fn decode_screencast(value: Value) -> Result<ScreencastFrame, BrowserError> {
    let params = value.get("params").unwrap_or(&Value::Null);
    let sequence = params.get("sessionId").and_then(Value::as_u64).unwrap_or(0);
    crate::frames::decode_image(params, sequence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use image::{codecs::jpeg::JpegEncoder, ExtendedColorType};
    use std::{net::TcpListener, thread};
    use tungstenite::accept;

    fn read_json(socket: &mut WebSocket<TcpStream>) -> Value {
        let message = socket.read().unwrap();
        serde_json::from_str(message.to_text().unwrap()).unwrap()
    }

    fn send_json(socket: &mut WebSocket<TcpStream>, message: Value) {
        socket
            .send(Message::Text(message.to_string().into()))
            .unwrap();
    }

    #[test]
    fn start_accepts_and_acknowledges_frames_that_precede_the_cdp_reply() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/devtools/browser", listener.local_addr().unwrap());
        let peer = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut socket = accept(tcp).unwrap();
            let start = read_json(&mut socket);
            assert_eq!(start["method"], "Page.startScreencast");
            assert_eq!(start["params"]["everyNthFrame"], 5);
            assert_eq!(start["params"]["quality"], 70);

            let mut bytes = Vec::new();
            JpegEncoder::new(&mut bytes)
                .encode(&[0; 6], 2, 1, ExtendedColorType::Rgb8)
                .unwrap();
            send_json(
                &mut socket,
                json!({
                    "method":"Page.screencastFrame", "sessionId":"page-session",
                    "params":{"sessionId":42,"data":STANDARD.encode(bytes)}
                }),
            );
            let ack = read_json(&mut socket);
            assert_eq!(ack["method"], "Page.screencastFrameAck");
            assert_eq!(ack["sessionId"], "page-session");
            assert_eq!(ack["params"]["sessionId"], 42);
            send_json(&mut socket, json!({"id":ack["id"],"result":{}}));
            send_json(&mut socket, json!({"id":start["id"],"result":{}}));

            let stop = read_json(&mut socket);
            assert_eq!(stop["method"], "Page.stopScreencast");
            send_json(&mut socket, json!({"id":stop["id"],"result":{}}));
        });

        let mut cdp = Cdp::connect_local(&url, "test", Duration::from_secs(3)).unwrap();
        cdp.start_screencast(Some("page-session"), 12, 70).unwrap();
        let frame = cdp
            .read_paced_screencast_frame(Some("page-session"))
            .unwrap();
        assert_eq!((frame.sequence, frame.width, frame.height), (42, 2, 1));
        cdp.stop_screencast(Some("page-session")).unwrap();
        peer.join().unwrap();
    }
}
