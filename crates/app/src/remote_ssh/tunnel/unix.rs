use std::fs::Permissions;
use std::io::{self, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use super::super::{closed_error, timeout, IO_POLL};
use super::{Endpoint, Tunnel};

pub(crate) type Reader = UnixStream;

#[derive(Clone)]
pub(crate) struct Writer(Arc<UnixStream>);

impl Writer {
    pub(crate) fn disconnect(&self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

impl Write for &Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.as_ref().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn connect(
    endpoint: &Endpoint,
    closed: &AtomicBool,
    deadline: Instant,
) -> io::Result<(Reader, Writer, Tunnel)> {
    let dir = tempfile::Builder::new()
        .prefix("gsh-ssh-")
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in("/tmp")?;
    let path = dir.path().join("remote.sock");
    let child = endpoint
        .command()
        .args([
            "-N",
            "-oExitOnForwardFailure=yes",
            "-oStreamLocalBindMask=0177",
            "-oStreamLocalBindUnlink=no",
        ])
        .arg("-L")
        .arg(format!("{}:{}", path.display(), endpoint.socket))
        .arg("--")
        .arg(&endpoint.target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?;
    let mut tunnel = Tunnel { child, _dir: dir };
    loop {
        if closed.load(Ordering::Acquire) {
            return Err(closed_error());
        }
        if let Some(status) = tunnel.child.try_wait()? {
            return Err(io::Error::other(crate::labels::remote_ssh_exit(status)));
        }
        match UnixStream::connect(&path) {
            Ok(stream) => {
                stream.set_read_timeout(Some(IO_POLL))?;
                stream.set_write_timeout(Some(IO_POLL))?;
                let writer = Writer(Arc::new(stream.try_clone()?));
                return Ok((stream, writer, tunnel));
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) => {}
            Err(error) => return Err(error),
        }
        if Instant::now() >= deadline {
            return Err(timeout(crate::labels::REMOTE_SSH_OPEN_TIMEOUT));
        }
        thread::sleep(Duration::from_millis(30));
    }
}
