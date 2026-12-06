use std::io::{self, Cursor, Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;

use super::super::{closed_error, timeout, IO_POLL};
use super::{Endpoint, Tunnel};

pub(crate) struct Reader {
    output: mpsc::Receiver<io::Result<Vec<u8>>>,
    buffered: Cursor<Vec<u8>>,
    disconnected: Arc<AtomicBool>,
}

impl Read for Reader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.disconnected.load(Ordering::Acquire) {
            return Err(closed_error());
        }
        let count = self.buffered.read(buffer)?;
        if count != 0 || buffer.is_empty() {
            return Ok(count);
        }
        let bytes = self
            .output
            .recv_timeout(IO_POLL)
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => io::Error::from(io::ErrorKind::TimedOut),
                mpsc::RecvTimeoutError::Disconnected => io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    crate::labels::REMOTE_SSH_STDIO_CLOSED,
                ),
            })??;
        self.buffered = Cursor::new(bytes);
        self.buffered.read(buffer)
    }
}

struct Input {
    bytes: Vec<u8>,
    done: mpsc::SyncSender<io::Result<()>>,
}

#[derive(Clone)]
pub(crate) struct Writer {
    input: mpsc::Sender<Input>,
    disconnected: Arc<AtomicBool>,
}

impl Writer {
    pub(crate) fn disconnect(&self) {
        self.disconnected.store(true, Ordering::Release);
    }
}

impl Write for &Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.disconnected.load(Ordering::Acquire) {
            return Err(closed_error());
        }
        let (done, result) = mpsc::sync_channel(1);
        self.input
            .send(Input {
                bytes: bytes.to_vec(),
                done,
            })
            .map_err(|_| closed_error())?;
        match result.recv_timeout(IO_POLL) {
            Ok(result) => result.map(|()| bytes.len()),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.disconnect();
                Err(timeout(crate::labels::REMOTE_SSH_WRITE_TIMEOUT))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(closed_error()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn connect(
    endpoint: &Endpoint,
    closed: &AtomicBool,
) -> io::Result<(Reader, Writer, Tunnel)> {
    if closed.load(Ordering::Acquire) {
        return Err(closed_error());
    }
    // TODO(gsh-proc): HideConsole
    let child = command(endpoint).spawn()?;
    let mut tunnel = Tunnel { child };
    let mut stdin = tunnel.child.stdin.take().ok_or_else(closed_error)?;
    let mut stdout = tunnel.child.stdout.take().ok_or_else(closed_error)?;
    let (input, requests) = mpsc::channel::<Input>();
    let (replies, output) = mpsc::sync_channel(8);
    let disconnected = Arc::new(AtomicBool::new(false));

    // Blocking child pipes live off the UI and PTY threads. The tunnel kills the
    // child on drop, unblocking its pipes. The bounded output queue applies backpressure.
    thread::Builder::new().spawn(move || {
        let mut buffer = [0; 8192];
        loop {
            match stdout.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    let Some(bytes) = buffer.get(..count) else {
                        break;
                    };
                    if replies.send(Ok(bytes.to_vec())).is_err() {
                        break;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    let _ = replies.send(Err(error));
                    break;
                }
            }
        }
    })?;
    thread::Builder::new().spawn(move || {
        while let Ok(Input { bytes, done }) = requests.recv() {
            let result = stdin.write_all(&bytes);
            let failed = result.is_err();
            if done.send(result).is_err() || failed {
                break;
            }
        }
    })?;
    Ok((
        Reader {
            output,
            buffered: Cursor::default(),
            disconnected: Arc::clone(&disconnected),
        },
        Writer {
            input,
            disconnected,
        },
        tunnel,
    ))
}

fn command(endpoint: &Endpoint) -> Command {
    // A private stdio channel keeps other local users away from the unauthenticated RPC.
    // OpenSSH resolves known_hosts against %USERPROFILE% and honors ssh_config overrides.
    let mut command = endpoint.command();
    command
        .arg("-oClearAllForwardings=yes")
        .arg("-W")
        .arg(&endpoint.socket)
        .arg("--")
        .arg(&endpoint.target)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_a_private_stdio_channel_with_strict_host_verification() {
        let endpoint = Endpoint::new(
            "dev@host".into(),
            "/home/dev/.gsh/run/gsh-server.sock".into(),
            2222,
            Some(r"C:\Users\dev user\.ssh\id_ed25519".into()),
        )
        .unwrap();
        let command = command(&endpoint);
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        assert_eq!(command.get_program(), "ssh.exe");
        assert!(args.contains(&"-oStrictHostKeyChecking=yes"));
        assert!(args.contains(&"-oClearAllForwardings=yes"));
        assert!(args
            .windows(2)
            .any(|pair| pair == ["-W", "/home/dev/.gsh/run/gsh-server.sock"]));
        assert!(args
            .windows(2)
            .any(|pair| pair == ["-i", r"C:\Users\dev user\.ssh\id_ed25519"]));
        assert!(args.windows(2).any(|pair| pair == ["-p", "2222"]));
        assert!(args.ends_with(&["--", "dev@host"]));
    }
}
