//! Captura de uma página existente por uma sessão CDP separada da navegação.

use std::{
    io::{self, Cursor},
    thread,
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::STANDARD, Engine};
use gsh_mobile::{BrowserFrame, FramePacer, FrameSubscription};
use image::{ImageFormat, ImageReader};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{daemon, BrowserError, Cdp, ScreencastFrame};

const IO_POLL: Duration = Duration::from_millis(750);
// The mobile wire encodes each byte as up to four JSON bytes, including its comma.
const MAX_IMAGE_BYTES: usize = 500 * 1024;

#[derive(Deserialize)]
struct FrameTarget {
    url: String,
    token: String,
    target: String,
}

pub fn stream_frames(
    page: &str,
    fallback_page: Option<&str>,
    max_fps: u8,
    quality: u8,
    subscription: &FrameSubscription,
) -> Result<(), BrowserError> {
    stream_frames_to(
        page,
        fallback_page,
        max_fps,
        quality,
        || subscription.is_active(),
        |frame| {
            subscription.publish(BrowserFrame {
                agent_id: String::new(),
                sequence: frame.sequence,
                mime: frame.mime,
                bytes: frame.bytes,
                width: frame.width,
                height: frame.height,
            })
        },
    )
}

pub fn stream_frames_to(
    page: &str,
    fallback_page: Option<&str>,
    max_fps: u8,
    quality: u8,
    is_active: impl Fn() -> bool,
    mut publish: impl FnMut(ScreencastFrame) -> bool,
) -> Result<(), BrowserError> {
    if !is_active() {
        return Ok(());
    }
    let target: FrameTarget = serde_json::from_str(&daemon::frame_target(page, fallback_page)?)?;
    if !is_active() {
        return Ok(());
    }
    let mut cdp = Cdp::connect_local(&target.url, &target.token, IO_POLL)?;
    let attached = cdp.call(
        "Target.attachToTarget",
        json!({"targetId":target.target,"flatten":true}),
        None,
    )?;
    let session = attached
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| BrowserError::Message("missing capture session".into()))?;
    let mut pacer =
        FramePacer::new(max_fps).map_err(|error| BrowserError::Message(error.to_string()))?;
    let started = Instant::now();
    let screenshot_interval = Duration::from_millis(1000_u64.div_ceil(u64::from(max_fps)));
    let mut next_screenshot = started;
    let mut sequence = 0_u64;
    let screencast = match cdp.start_screencast(Some(session), max_fps, quality) {
        Ok(()) => true,
        Err(BrowserError::Cdp(_)) => false,
        Err(error) => return Err(error),
    };

    let result = (|| {
        while is_active() {
            let mut frame = if screencast {
                match cdp.read_screencast_frame(Some(session)) {
                    Ok(frame) if pacer.should_send(elapsed_ms(started)) => frame,
                    Ok(_) => continue,
                    Err(error) if is_idle(&error) => continue,
                    Err(error) => return Err(error),
                }
            } else {
                let wait = next_screenshot.saturating_duration_since(Instant::now());
                if !wait.is_zero() {
                    thread::sleep(wait.min(Duration::from_millis(50)));
                    continue;
                }
                let params = cdp.call(
                    "Page.captureScreenshot",
                    json!({"format":"jpeg","quality":quality}),
                    Some(session),
                )?;
                let frame = decode_image(&params, sequence)?;
                next_screenshot = Instant::now() + screenshot_interval;
                frame
            };
            if frame.bytes.len() > MAX_IMAGE_BYTES {
                continue;
            }
            let page = cdp.call(
                "Runtime.evaluate",
                json!({"expression":"JSON.stringify({url:location.href,title:document.title})","returnByValue":true}),
                Some(session),
            )?;
            if let Some(details) = page
                .pointer("/result/value")
                .and_then(Value::as_str)
                .and_then(|value| serde_json::from_str::<Value>(value).ok())
            {
                frame.page_url = details
                    .get("url")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                frame.page_title = details
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            sequence = sequence.saturating_add(1);
            if !publish(ScreencastFrame { sequence, ..frame }) {
                break;
            }
        }
        Ok(())
    })();
    if screencast {
        // Closing this dedicated websocket also releases the CDP session.
        let _ = cdp.stop_screencast(Some(session));
    }
    result
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn is_idle(error: &BrowserError) -> bool {
    matches!(error, BrowserError::Ws(error)
        if matches!(error.as_ref(), tungstenite::Error::Io(io)
            if matches!(io.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)))
}

pub(crate) fn decode_image(params: &Value, sequence: u64) -> Result<ScreencastFrame, BrowserError> {
    let encoded = params
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(|| BrowserError::Message("missing browser image".into()))?;
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|error| BrowserError::Message(error.to_string()))?;
    let format =
        image::guess_format(&bytes).map_err(|error| BrowserError::Message(error.to_string()))?;
    let mime = match format {
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::Png => "image/png",
        _ => {
            return Err(BrowserError::Message(
                "unsupported browser image format".into(),
            ))
        }
    };
    let (width, height) = ImageReader::with_format(Cursor::new(&bytes), format)
        .into_dimensions()
        .map_err(|error| BrowserError::Message(error.to_string()))?;
    Ok(ScreencastFrame {
        sequence,
        mime: mime.to_owned(),
        bytes,
        width,
        height,
        page_url: None,
        page_title: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{codecs::jpeg::JpegEncoder, ExtendedColorType};

    #[test]
    fn browser_frame_dimensions_come_from_the_encoded_image() {
        let mut bytes = Vec::new();
        JpegEncoder::new(&mut bytes)
            .encode(&[0; 18], 3, 2, ExtendedColorType::Rgb8)
            .unwrap();
        let frame = decode_image(
            &json!({
                "data":STANDARD.encode(&bytes),
                "metadata":{"deviceWidth":300,"deviceHeight":200}
            }),
            7,
        )
        .unwrap();
        assert_eq!((frame.width, frame.height, frame.sequence), (3, 2, 7));
        assert_eq!(frame.mime, "image/jpeg");
        assert_eq!(frame.bytes, bytes);
    }
}
