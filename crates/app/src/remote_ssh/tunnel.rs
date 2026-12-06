use std::io;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(super) use unix::{Reader, Writer};
#[cfg(windows)]
pub(super) use windows::{Reader, Writer};

#[derive(Clone)]
pub(super) struct Endpoint {
    target: String,
    socket: String,
    port: u16,
    identity_file: Option<String>,
}

impl Endpoint {
    pub(super) fn new(
        target: String,
        socket: String,
        port: u16,
        identity_file: Option<String>,
    ) -> io::Result<Self> {
        let identity_file = identity_file.map(|path| {
            if let Some(private_path) = path.strip_suffix(".pub") {
                let private = Path::new(private_path);
                if private.is_file() {
                    return private.to_string_lossy().into_owned();
                }
            }
            path
        });
        let valid_target = |s: &str| {
            !s.is_empty()
                && !s.starts_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-:".contains(&b))
        };
        let valid = match target.split_once('@') {
            Some((user, host)) => valid_target(user) && valid_target(host) && !user.contains(':'),
            None => valid_target(&target),
        };
        if !valid || target.len() > 255 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Alvo SSH inválido",
            ));
        }
        if port == 0
            || identity_file
                .as_ref()
                .is_some_and(|path| path.is_empty() || path.chars().any(char::is_control))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Configuração de autenticação SSH inválida",
            ));
        }
        if !socket.starts_with('/')
            || socket.len() > 107
            || socket
                .bytes()
                .any(|b| b.is_ascii_control() || b":%".contains(&b))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Informe um caminho absoluto válido para o socket do gsh-server",
            ));
        }
        Ok(Self {
            target,
            socket,
            port,
            identity_file,
        })
    }

    pub(super) fn connect(
        &self,
        closed: &AtomicBool,
        _deadline: Instant,
    ) -> io::Result<(Reader, Writer, Tunnel)> {
        #[cfg(unix)]
        return unix::connect(self, closed, _deadline);
        #[cfg(windows)]
        return windows::connect(self, closed);
    }

    fn command(&self) -> Command {
        let mut command = Command::new(if cfg!(windows) { "ssh.exe" } else { "ssh" });
        gsh_proc::HideConsole::hide_console(&mut command);
        command
            .arg("-T")
            .args([
                "-oBatchMode=yes",
                "-oStrictHostKeyChecking=yes",
                "-oUpdateHostKeys=no",
                "-oVerifyHostKeyDNS=no",
                "-oNoHostAuthenticationForLocalhost=no",
                "-oPermitLocalCommand=no",
                "-oConnectTimeout=8",
                "-oServerAliveInterval=5",
                "-oServerAliveCountMax=2",
                "-oForwardAgent=no",
                "-oForwardX11=no",
                "-oControlMaster=no",
                "-oControlPath=none",
                "-oForkAfterAuthentication=no",
            ])
            .arg("-p")
            .arg(self.port.to_string());
        if let Some(identity) = self.identity_file.as_deref() {
            command.arg("-i").arg(identity).arg("-oIdentitiesOnly=yes");
        }
        command
    }
}

pub(super) struct Tunnel {
    child: Child,
    #[cfg(unix)]
    _dir: tempfile::TempDir,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        // The child can already have exited (e.g. after an SSH error).
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
