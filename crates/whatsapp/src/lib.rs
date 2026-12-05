#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod daemon;
mod device;
mod policy;

pub use daemon::{daemon_main, normalize_chat};
pub use device::{linked_device, Event};
pub use gsh_ipc::whatsapp::{data_dir, owner_request, request, PendingSend, Request, Response};
pub use policy::{sanitize_untrusted, RateLimit, Store};

use thiserror::Error;

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("{0}")]
    Invalid(&'static str),
}

pub fn normalize_phone(input: &str) -> Result<String, Error> {
    let digits = input.strip_prefix('+').map_or(input, |phone| phone);
    if !(7..=15).contains(&digits.len())
        || digits.starts_with('0')
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(Error::Invalid(
            "use an international phone number with country code",
        ));
    }
    Ok(digits.to_owned())
}

fn qr_code(value: &str) -> Result<qrcode::QrCode, Error> {
    qrcode::QrCode::new(value).map_err(|_| Error::Invalid("invalid QR payload"))
}

pub fn qr_modules(value: &str) -> Result<Vec<Vec<bool>>, Error> {
    let code = qr_code(value)?;
    Ok(code
        .to_colors()
        .chunks(code.width())
        .map(|row| {
            row.iter()
                .map(|color| *color == qrcode::Color::Dark)
                .collect()
        })
        .collect())
}

pub fn render_qr_terminal(value: &str) -> Result<String, Error> {
    use qrcode::render::unicode;
    let image = qr_code(value)?
        .render::<unicode::Dense1x2>()
        .quiet_zone(true)
        .build();
    Ok(image
        .lines()
        .map(|line| format!("\x1b[30;107m{line}\x1b[0m"))
        .collect::<Vec<_>>()
        .join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_is_an_international_number() {
        assert_eq!(normalize_phone("+5511999999999").unwrap(), "5511999999999");
        for invalid in [
            "05511999999999",
            "+",
            "123456",
            "5551234x",
            "1234567890123456",
        ] {
            assert!(normalize_phone(invalid).is_err());
        }
    }

    #[test]
    fn qr_payload_has_square_modules_and_terminal_quiet_zone() {
        let modules = qr_modules("linked-device-pairing").unwrap();
        assert!(modules.len() > 20);
        assert!(modules.iter().all(|row| row.len() == modules.len()));
        let terminal = render_qr_terminal("linked-device-pairing").unwrap();
        let first_row = terminal.lines().next().unwrap();
        let quiet_zone = first_row
            .strip_prefix("\x1b[30;107m")
            .unwrap()
            .strip_suffix("\x1b[0m")
            .unwrap();
        assert_eq!(quiet_zone.chars().count(), modules.len() + 8);
        assert!(quiet_zone.chars().all(|pixel| pixel == ' '));
    }

    #[test]
    fn protocol_roundtrips_owner_and_agent_commands() {
        for request in [
            Request::Pair {
                phone: Some("5511999999999".into()),
            },
            Request::Pending,
            Request::Decide {
                id: "42".into(),
                send: false,
            },
            Request::Read {
                chat: "123@g.us".into(),
                limit: Some(2),
            },
        ] {
            let frame = serde_json::to_string(&request).unwrap();
            assert_eq!(serde_json::from_str::<Request>(&frame).unwrap(), request);
        }
    }
}
