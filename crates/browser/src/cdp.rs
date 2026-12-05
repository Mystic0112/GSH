use serde_json::{json, Value};
use std::{net::TcpStream, time::Duration};
use std::time::Instant;
use thiserror::Error;
use tungstenite::{client::IntoClientRequest, http::header::AUTHORIZATION, Message, WebSocket};
use gsh_mobile::FramePacer;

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
    ws: WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>,
    id: u64,
    screencast_started: Instant,
    frame_pacer: Option<FramePacer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreencastFrame {
    pub sequence: u64,
    pub mime: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}
impl Cdp {
    pub fn connect(url: &str, token: &str) -> Result<Self, BrowserError> {
        let mut req = url.into_client_request()?;
        req.headers_mut().insert(
            AUTHORIZATION,
            format!("Bearer {token}")
                .parse()
                .map_err(|_| BrowserError::Message("invalid CDP authorization header".into()))?,
        );
        let (ws, _) = tungstenite::connect(req)?;
        if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_ref() {
            s.set_read_timeout(Some(Duration::from_secs(30)))?;
        }
        Ok(Self { ws, id: 0, screencast_started: Instant::now(), frame_pacer: None })
    }
    pub fn call(
        &mut self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value, BrowserError> {
        self.id += 1;
        let id = self.id;
        let mut msg = json!({"id":id,"method":method,"params":params});
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        self.ws.send(Message::Text(msg.to_string().into()))?;
        loop {
            let m = self.ws.read()?;
            if let Message::Text(t) = m {
                let v: Value = serde_json::from_str(&t)?;
                if v.get("id").and_then(Value::as_u64) == Some(id) {
                    if let Some(e) = v.get("error") {
                        return Err(BrowserError::Cdp(e.to_string()));
                    }
                    return Ok(v.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        }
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
        loop {
            let message = self.ws.read()?;
            let Message::Text(text) = message else { continue };
            let value: Value = serde_json::from_str(&text)?;
            if value.get("method").and_then(Value::as_str) != Some("Page.screencastFrame") {
                continue;
            }
            let params = value.get("params").cloned().unwrap_or(Value::Null);
            let ack = params.get("sessionId").and_then(Value::as_u64).unwrap_or(0);
            let session_id = value
                .get("sessionId")
                .and_then(Value::as_str)
                .or(session);
            self.call("Page.screencastFrameAck", json!({"sessionId":ack}), session_id)?;
            let encoded = params.get("data").and_then(Value::as_str).unwrap_or_default();
            let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded)
                .map_err(|error| BrowserError::Message(format!("invalid screencast image: {error}")))?;
            let metadata = params.get("metadata").cloned().unwrap_or(Value::Null);
            let width = metadata.get("deviceWidth").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
            let height = metadata.get("deviceHeight").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
            return Ok(ScreencastFrame { sequence: ack, mime: "image/jpeg".into(), bytes, width, height });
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
            if self.frame_pacer.as_mut().is_none_or(|pacer| pacer.should_send(now_ms)) {
                return Ok(frame);
            }
        }
    }

    pub fn stop_screencast(&mut self, session: Option<&str>) -> Result<(), BrowserError> {
        self.call("Page.stopScreencast", json!({}), session)?;
        self.frame_pacer = None;
        Ok(())
    }
}
