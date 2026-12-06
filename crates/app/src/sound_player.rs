//! Reprodução pequena de sons de notificação usando o player do sistema.

use std::path::Path;
use std::process::{Command, Stdio};

pub fn play(
    event: gsh_config::schema::SoundEvent,
    custom_file: Option<&str>,
    volume: f64,
) -> std::io::Result<()> {
    let default_sound = custom_file
        .filter(|value| !value.trim().is_empty())
        .is_none();
    let owned_path = if let Some(custom) = custom_file.filter(|value| !value.trim().is_empty()) {
        Path::new(custom).to_path_buf()
    } else {
        let (name, bytes): (&str, &[u8]) = match event {
            gsh_config::schema::SoundEvent::TurnDone => (
                "turn_done",
                include_bytes!("../assets/sounds/turn_done.wav"),
            ),
            gsh_config::schema::SoundEvent::ActionRequired => (
                "action_required",
                include_bytes!("../assets/sounds/action_required.wav"),
            ),
        };
        let path = std::env::temp_dir().join(format!(
            "gsh-notification-{}-{name}.wav",
            std::process::id()
        ));
        std::fs::write(&path, bytes)?;
        path
    };
    let path = owned_path.as_path();
    if !path.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "arquivo de áudio ausente",
        ));
    }
    #[cfg(not(target_os = "windows"))]
    let volume = volume.clamp(0.0, 100.0) / 100.0;
    #[cfg(target_os = "windows")]
    let _ = volume;
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("afplay");
        command.arg("-v").arg(volume.to_string());
        command.arg(path);
        command
    };
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = Command::new("paplay");
        command
            .arg("--volume")
            .arg(((volume * 65536.0) as u32).to_string());
        command.arg(path);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("powershell");
        gsh_proc::HideConsole::hide_console(&mut command);
        command
            .args([
                "-NoProfile",
                "-Command",
                "(New-Object Media.SoundPlayer $args[0]).PlaySync()",
            ])
            .arg(path);
        command
    };
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let cleanup_path = default_sound.then(|| owned_path.clone());
    std::thread::spawn(move || {
        let _ = child.wait();
        if let Some(path) = cleanup_path {
            let _ = std::fs::remove_file(path);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::play;

    #[test]
    fn missing_custom_sound_returns_a_typed_io_error() {
        assert!(play(
            gsh_config::schema::SoundEvent::TurnDone,
            Some("/path/that/does/not/exist.wav"),
            50.0
        )
        .is_err());
    }
}
