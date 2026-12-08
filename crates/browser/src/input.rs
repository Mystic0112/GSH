use crate::{BrowserError, Cdp};
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PagePoint {
    pub x: f64,
    pub y: f64,
}

/// Convert a point in the rendered image to Chrome CSS viewport coordinates.
pub fn map_point(
    x: f64,
    y: f64,
    image_w: u32,
    image_h: u32,
    view_w: f64,
    view_h: f64,
    device_scale_factor: f64,
) -> Option<PagePoint> {
    if !x.is_finite()
        || !y.is_finite()
        || !view_w.is_finite()
        || !view_h.is_finite()
        || !device_scale_factor.is_finite()
        || image_w == 0
        || image_h == 0
        || view_w <= 0.0
        || view_h <= 0.0
        || device_scale_factor <= 0.0
    {
        return None;
    }
    let fit = (view_w / f64::from(image_w)).min(view_h / f64::from(image_h));
    let drawn_w = f64::from(image_w) * fit;
    let drawn_h = f64::from(image_h) * fit;
    let offset_x = (view_w - drawn_w) / 2.0;
    let offset_y = (view_h - drawn_h) / 2.0;
    if x < offset_x || y < offset_y || x >= offset_x + drawn_w || y >= offset_y + drawn_h {
        return None;
    }
    Some(PagePoint {
        x: (x - offset_x) / fit / device_scale_factor,
        y: (y - offset_y) / fit / device_scale_factor,
    })
}

pub fn mouse(
    cdp: &mut Cdp,
    session: &str,
    kind: &str,
    x: f64,
    y: f64,
    button: &str,
) -> Result<(), BrowserError> {
    if !matches!(kind, "mouseMoved" | "mousePressed" | "mouseReleased")
        || !matches!(
            button,
            "none" | "left" | "middle" | "right" | "back" | "forward"
        )
        || !x.is_finite()
        || !y.is_finite()
    {
        return Err(BrowserError::Message("invalid browser mouse event".into()));
    }
    let params = if kind == "mouseMoved" {
        json!({"type":kind,"x":x,"y":y,"button":button})
    } else {
        json!({"type":kind,"x":x,"y":y,"button":button,"clickCount":1})
    };
    cdp.call("Input.dispatchMouseEvent", params, Some(session))?;
    Ok(())
}

pub fn wheel(
    cdp: &mut Cdp,
    session: &str,
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
) -> Result<(), BrowserError> {
    if [x, y, dx, dy].iter().any(|n| !n.is_finite()) {
        return Err(BrowserError::Message("invalid browser wheel event".into()));
    }
    cdp.call(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseWheel","x":x,"y":y,"deltaX":dx,"deltaY":dy}),
        Some(session),
    )?;
    Ok(())
}

pub fn key(
    cdp: &mut Cdp,
    session: &str,
    down: bool,
    key: &str,
    code: &str,
    modifiers: u8,
) -> Result<(), BrowserError> {
    if key.is_empty() || key.len() > 64 || code.len() > 64 || modifiers & !15 != 0 {
        return Err(BrowserError::Message("invalid browser key event".into()));
    }
    let kind = if down { "keyDown" } else { "keyUp" };
    cdp.call(
        "Input.dispatchKeyEvent",
        json!({"type":kind,"key":key,"code":code,"modifiers":modifiers}),
        Some(session),
    )?;
    Ok(())
}

pub fn insert_text(cdp: &mut Cdp, session: &str, text: &str) -> Result<(), BrowserError> {
    if text.len() > 16 * 1024 {
        return Err(BrowserError::Message(
            "browser text input is too long".into(),
        ));
    }
    cdp.call("Input.insertText", json!({"text":text}), Some(session))?;
    Ok(())
}

pub fn resize(
    cdp: &mut Cdp,
    session: &str,
    width: u32,
    height: u32,
    device_scale_factor: f64,
) -> Result<(), BrowserError> {
    if width == 0
        || height == 0
        || width > 4096
        || height > 4096
        || !device_scale_factor.is_finite()
        || !(0.25..=4.0).contains(&device_scale_factor)
    {
        return Err(BrowserError::Message(
            "invalid browser viewport size".into(),
        ));
    }
    cdp.call(
        "Emulation.setDeviceMetricsOverride",
        json!({"width":width,"height":height,"deviceScaleFactor":device_scale_factor,"mobile":false}),
        Some(session),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::net::TcpStream;
    use std::{net::TcpListener, thread, time::Duration};
    use tungstenite::{accept, Message, WebSocket};

    fn read_json(socket: &mut WebSocket<TcpStream>) -> Value {
        let message = socket.read().unwrap();
        serde_json::from_str(message.to_text().unwrap()).unwrap()
    }

    #[test]
    fn maps_widget_coordinates_to_css_viewport_and_rejects_outside_points() {
        assert_eq!(
            map_point(50.0, 25.0, 1000, 500, 500.0, 250.0, 1.0),
            Some(PagePoint { x: 100.0, y: 50.0 })
        );
        assert_eq!(map_point(501.0, 10.0, 1000, 500, 500.0, 250.0, 1.0), None);
        assert_eq!(
            map_point(50.0, 25.0, 1000, 500, f64::INFINITY, 250.0, 1.0),
            None
        );
        assert_eq!(map_point(f64::NAN, 0.0, 100, 100, 100.0, 100.0, 1.0), None);
        assert_eq!(
            map_point(50.0, 125.0, 1000, 500, 500.0, 300.0, 2.0),
            Some(PagePoint { x: 50.0, y: 100.0 })
        );
        assert_eq!(map_point(250.0, 10.0, 1000, 500, 500.0, 300.0, 1.0), None);
    }

    #[test]
    fn dispatches_input_and_viewport_commands_over_mock_cdp() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/devtools/browser", listener.local_addr().unwrap());
        let peer = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let mut socket = accept(tcp).unwrap();
            for (method, params) in [
                (
                    "Input.dispatchMouseEvent",
                    json!({"type":"mousePressed","x":4.0,"y":5.0,"button":"left","clickCount":1}),
                ),
                (
                    "Input.dispatchMouseEvent",
                    json!({"type":"mouseWheel","x":4.0,"y":5.0,"deltaX":0.0,"deltaY":12.0}),
                ),
                (
                    "Input.dispatchKeyEvent",
                    json!({"type":"keyDown","key":"Enter","code":"Enter","modifiers":0}),
                ),
                ("Input.insertText", json!({"text":"hello"})),
                (
                    "Emulation.setDeviceMetricsOverride",
                    json!({"width":800,"height":600,"deviceScaleFactor":1.0,"mobile":false}),
                ),
            ] {
                let request = read_json(&mut socket);
                assert_eq!(request["method"], method);
                assert_eq!(request["params"], params);
                socket
                    .send(Message::Text(
                        json!({"id":request["id"],"result":{}}).to_string().into(),
                    ))
                    .unwrap();
            }
        });
        let mut cdp = Cdp::connect_local(&url, "", Duration::from_secs(3)).unwrap();
        mouse(&mut cdp, "session", "mousePressed", 4.0, 5.0, "left").unwrap();
        wheel(&mut cdp, "session", 4.0, 5.0, 0.0, 12.0).unwrap();
        key(&mut cdp, "session", true, "Enter", "Enter", 0).unwrap();
        insert_text(&mut cdp, "session", "hello").unwrap();
        resize(&mut cdp, "session", 800, 600, 1.0).unwrap();
        peer.join().unwrap();
    }
}
