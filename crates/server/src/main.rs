use gsh_server::{default_endpoint_path, run_server};
use std::time::Duration;

fn main() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args == ["--version"] {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return std::process::ExitCode::SUCCESS;
    }
    if args == ["--help"] || args == ["-h"] {
        println!("Usage: gsh-server [--socket PATH] [--exit-on-idle SECONDS] [--idle-keeps-sessions] | install-autostart | uninstall-autostart");
        return std::process::ExitCode::SUCCESS;
    }
    let result = match args.as_slice() {
        [command] if command == "install-autostart" => install_autostart(),
        [command] if command == "uninstall-autostart" => uninstall_autostart(),
        _ => run(&args),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gsh-server: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run(args: &[std::ffi::OsString]) -> std::io::Result<()> {
    use std::{io, path::PathBuf};

    let mut socket = None;
    let mut idle_seconds = None;
    let mut idle_keeps_sessions = false;
    let mut remaining = args.iter();
    while let Some(argument) = remaining.next() {
        match argument.to_str() {
            Some("--socket") => {
                let path = remaining
                    .next()
                    .ok_or_else(|| io::Error::other("--socket requires a path"))?;
                socket = Some(PathBuf::from(path));
            }
            Some("--exit-on-idle") => {
                let seconds = remaining
                    .next()
                    .and_then(|value| value.to_str())
                    .and_then(|value| value.parse::<u64>().ok())
                    .ok_or_else(|| {
                        io::Error::other("--exit-on-idle requires non-negative seconds")
                    })?;
                idle_seconds = Some(seconds);
            }
            Some("--idle-keeps-sessions") => idle_keeps_sessions = true,
            _ => return Err(io::Error::other("invalid gsh-server argument")),
        }
    }
    let path = socket.map_or_else(default_endpoint_path, Ok)?;
    run_server(
        &path,
        idle_seconds.map(Duration::from_secs),
        idle_keeps_sessions,
    )
}

#[cfg(windows)]
fn install_autostart() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let task = format!("\"{}\"", exe.display());
    run_schtasks([
        "/Create",
        "/SC",
        "ONLOGON",
        "/TN",
        "GSH Server",
        "/TR",
        &task,
        "/F",
    ])
}

#[cfg(not(windows))]
fn install_autostart() -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "install-autostart is supported on Windows",
    ))
}

#[cfg(windows)]
fn uninstall_autostart() -> std::io::Result<()> {
    run_schtasks(["/Delete", "/TN", "GSH Server", "/F"])
}

#[cfg(not(windows))]
fn uninstall_autostart() -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "uninstall-autostart is supported on Windows",
    ))
}

#[cfg(windows)]
fn run_schtasks<const N: usize>(args: [&str; N]) -> std::io::Result<()> {
    let status = std::process::Command::new("schtasks.exe")
        .args(args)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "schtasks failed with {status}"
        )))
    }
}
