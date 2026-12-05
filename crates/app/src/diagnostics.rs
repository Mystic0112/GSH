//! Log local de inicialização e erros para o painel de Diagnóstico.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const RETENTION_DAYS: u64 = 7;

pub fn directory() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".gsh").join("logs"))
}

pub fn current_file() -> Option<PathBuf> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let days = seconds / 86_400;
    let (year, month, day) = civil_date(days as i64);
    Some(directory()?.join(format!("gsh-{year:04}-{month:02}-{day:02}.log")))
}

pub fn log(tag: &str, message: &str) {
    let Some(file) = current_file() else { return };
    let Some(parent) = file.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let line = format!("{timestamp} [{tag}] {message}\n");
    if std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .and_then(|mut output| std::io::Write::write_all(&mut output, line.as_bytes()))
        .is_err()
    {
        return;
    }
    rotate_old_logs();
}

pub fn recent_tail(max_bytes: usize) -> String {
    let Some(file) = current_file() else {
        return String::new();
    };
    let Ok(contents) = std::fs::read_to_string(file) else {
        return String::new();
    };
    let mut start = contents.len().saturating_sub(max_bytes);
    while !contents.is_char_boundary(start) && start < contents.len() {
        start = start.saturating_add(1);
    }
    if let Some(tail) = contents.get(start..) {
        start = tail
            .find('\n')
            .map_or(start, |newline| start.saturating_add(newline + 1));
    }
    contents
        .get(start..)
        .map_or_else(String::new, ToOwned::to_owned)
}

pub fn issue_url(version: &str) -> String {
    let body = crate::labels::SETTINGS_DIAGNOSTICS_ISSUE_BODY
        .replace("{version}", version)
        .replace("{os}", std::env::consts::OS)
        .replace("{log}", &recent_tail(1_200));
    format!(
        "https://github.com/jacobaraujo7/remote_pi/issues/new?title={}&body={}",
        encode_query(crate::labels::SETTINGS_DIAGNOSTICS_ISSUE_TITLE),
        encode_query(&body)
    )
}

fn encode_query(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}

fn rotate_old_logs() {
    let Some(directory) = directory() else { return };
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return;
    };
    let cutoff = SystemTime::now().checked_sub(std::time::Duration::from_secs(
        RETENTION_DAYS.saturating_mul(86_400),
    ));
    let Some(cutoff) = cutoff else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_log = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("gsh-") && name.ends_with(".log"));
        if is_log
            && entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .is_some_and(|modified| modified < cutoff)
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn civil_date(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::{civil_date, issue_url};

    #[test]
    fn converts_epoch_days_to_calendar_date() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(20_000), (2024, 10, 4));
    }

    #[test]
    fn issue_draft_is_encoded_and_contains_environment_details() {
        let url = issue_url("1.2.3");
        assert!(url.starts_with("https://github.com/jacobaraujo7/remote_pi/issues/new?"));
        assert!(url.contains("%5Bgsh%5D"));
        assert!(url.contains("1.2.3"));
        assert!(!url.contains(' '));
    }
}
