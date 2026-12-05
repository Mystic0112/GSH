use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, Read, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant},
};

use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use serde::{Deserialize, Serialize};

const HISTORY_BYTES: usize = 4 * 1024 * 1024;
#[cfg(unix)]
const PUMP_BYTES: usize = 64 * 1024;
pub(crate) const MAX_INPUT_BYTES: usize = 16 * 1024;
const TICK: Duration = Duration::from_millis(8);

#[derive(Deserialize)]
pub(crate) struct Open {
    cmd: String,
    #[serde(default)]
    args: Vec<String>,
    cwd: Option<PathBuf>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default = "rows")]
    rows: u16,
    #[serde(default = "cols")]
    cols: u16,
    #[serde(default)]
    flow: bool,
}

fn rows() -> u16 {
    24
}

fn cols() -> u16 {
    80
}

pub(crate) fn dimensions(rows: u16, cols: u16) -> io::Result<PtySize> {
    if !(1..=500).contains(&rows) || !(1..=500).contains(&cols) {
        return Err(io::Error::other(
            "terminal dimensions must be between 1 and 500",
        ));
    }
    Ok(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    })
}

#[derive(Debug, Serialize)]
pub(crate) struct Info {
    pub(crate) id: String,
    pub(crate) pid: u32,
    cmd: String,
    rows: u16,
    cols: u16,
    len: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    exit: Option<u32>,
}

pub(crate) struct Session {
    pub(crate) id: String,
    pub(crate) pid: u32,
    pub(crate) flow: bool,
    command: String,
    output: Arc<Mutex<Output>>,
    commands: mpsc::SyncSender<Command>,
    stop: Arc<AtomicBool>,
}

enum Command {
    Input(Vec<u8>),
    Resize(PtySize),
}

struct Output {
    retained: VecDeque<u8>,
    end: u64,
    size: PtySize,
    exit: Option<(u32, Instant)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Output(u64, Vec<u8>),
    Exit(u32),
}

impl Session {
    pub(crate) fn open(spec: Open, local_client: bool) -> io::Result<Self> {
        let size = dimensions(spec.rows, spec.cols)?;
        let valid = |s: &str, max| s.len() <= max && !s.contains('\0');
        if !valid(&spec.cmd, 512)
            || spec.args.len() > 64
            || !spec.args.iter().all(|arg| valid(arg, 8192))
            || spec.env.len() > 256
        {
            return Err(io::Error::other("invalid terminal parameters"));
        }
        let cwd = spec
            .cwd
            .filter(|path| !path.as_os_str().is_empty())
            .or_else(default_home)
            .ok_or_else(|| io::Error::other("HOME is unset; specify cwd"))?;
        if !cwd.is_absolute() || cwd.to_string_lossy().contains('\0') || !cwd.is_dir() {
            return Err(io::Error::other(
                "cwd is not an absolute directory on the host",
            ));
        }
        let login_shell = spec.cmd.is_empty();
        let command = if login_shell {
            default_shell()?
        } else {
            spec.cmd
        };
        if !valid(&command, 512) {
            return Err(io::Error::other("invalid host login shell"));
        }
        let mut cmd = CommandBuilder::new(&command);
        cmd.cwd(cwd);
        if !local_client {
            for key in ["GSH_STATUS_SOCK", "GSH_STATUS_PORT", "GSH_STATUS_TOKEN"] {
                cmd.env_remove(key);
            }
        }
        #[cfg(unix)]
        cmd.env("TERM", "xterm-256color");
        #[cfg(windows)]
        cmd.env_remove("TERM");
        for (key, value) in &spec.env {
            if key.is_empty()
                || key.len() > 256
                || key.contains('=')
                || key.contains('\0')
                || value.len() > 32_768
                || value.contains('\0')
            {
                return Err(io::Error::other("invalid terminal environment"));
            }
            if !local_client
                && [
                    "GSH_STATUS_SOCK",
                    "GSH_STATUS_PORT",
                    "GSH_STATUS_TOKEN",
                    "GSH_REMOTE",
                ]
                .iter()
                .any(|reserved| key.eq_ignore_ascii_case(reserved))
            {
                continue;
            }
            #[cfg(windows)]
            if key.eq_ignore_ascii_case("TERM") {
                continue;
            }
            cmd.env(key, value);
        }
        if !local_client {
            cmd.env("GSH_REMOTE", "1");
        }
        if login_shell && spec.args.is_empty() && cfg!(unix) {
            cmd.arg("-l");
        } else {
            cmd.args(spec.args);
        }

        let pair = native_pty_system()
            .openpty(size)
            .map_err(io::Error::other)?;
        #[cfg(unix)]
        {
            let fd = pair
                .master
                .as_raw_fd()
                .ok_or_else(|| io::Error::other("PTY has no fd"))?;
            // SAFETY: fd is borrowed from the live portable-pty master, and F_GETFL/F_SETFL
            // only update its status flags before the worker begins using cloned handles.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let mut writer = pair.master.take_writer().map_err(io::Error::other)?;
        let output = Arc::new(Mutex::new(Output {
            retained: VecDeque::new(),
            end: 0,
            size,
            exit: None,
        }));
        let (commands, inbox) = mpsc::sync_channel(16);
        let stop = Arc::new(AtomicBool::new(false));

        let (started, ready) = mpsc::sync_channel(0);
        let worker_output = output.clone();
        let worker_stop = stop.clone();
        #[cfg(windows)]
        let (reader_sender, reader_receiver) = mpsc::sync_channel::<Vec<u8>>(16);
        #[cfg(windows)]
        let output_reader =
            thread::Builder::new()
                .name("gsh-pty-output".into())
                .spawn(move || {
                    let mut buffer = [0u8; 8192];
                    loop {
                        match reader.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(count) => {
                                if reader_sender
                                    .send(buffer.iter().take(count).copied().collect())
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                            Err(_) => break,
                        }
                    }
                })?;
        thread::Builder::new()
            .name("gsh-pty".into())
            .spawn(move || {
                let master = pair.master;
                let child = pair.slave.spawn_command(cmd).map_err(io::Error::other);
                drop(pair.slave);
                let mut child = match child {
                    Ok(child) => child,
                    Err(error) => {
                        let _ = started.send(Err(error));
                        return;
                    }
                };
                let Some(pid) = child.process_id() else {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = started.send(Err(io::Error::other("PTY child has no pid")));
                    return;
                };
                let mut pending: Option<Vec<u8>> = None;
                let mut offset = 0;
                if started.send(Ok(pid)).is_err() {
                    worker_stop.store(true, Ordering::Release);
                }
                let code = loop {
                    if worker_stop.load(Ordering::Acquire) {
                        #[cfg(windows)]
                        {
                            // ConPTY interprets the control byte as Ctrl+C for the child console.
                            let _ = writer.write_all(&[0x03]);
                            let deadline = Instant::now() + Duration::from_millis(750);
                            let mut windows_exit_code = None;
                            while Instant::now() < deadline {
                                if let Ok(Some(status)) = child.try_wait() {
                                    windows_exit_code = Some(status.exit_code());
                                    break;
                                }
                                thread::sleep(TICK);
                            }
                            if let Some(exit_code) = windows_exit_code {
                                break exit_code;
                            }
                        }
                        // portable-pty creates a process group with the unreaped child as its leader.
                        #[cfg(unix)]
                        {
                            // SAFETY: pid is the live child process-group leader created by portable-pty.
                            unsafe { libc::kill(-(pid as libc::pid_t), libc::SIGHUP) };
                        }
                        let _ = child.kill();
                        break child.wait().map_or(1, |status| status.exit_code());
                    }
                    #[cfg(unix)]
                    let read = drain(&mut reader, &worker_output);
                    #[cfg(windows)]
                    let read = drain_channel(&reader_receiver, &worker_output);
                    match child.try_wait() {
                        Ok(Some(status)) => break status.exit_code(),
                        Ok(None) => {}
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break 1,
                    }
                    let mut worked = read;
                    if let Some(bytes) = pending.as_ref() {
                        let Some(remaining) = bytes.get(offset..) else {
                            pending = None;
                            continue;
                        };
                        match writer.write(remaining) {
                            Ok(0) => pending = None,
                            Ok(count) => {
                                worked = true;
                                offset += count;
                                if offset == bytes.len() {
                                    pending = None;
                                }
                            }
                            Err(error)
                                if matches!(
                                    error.kind(),
                                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                                ) => {}
                            Err(_) => pending = None,
                        }
                    }
                    if pending.is_none() {
                        match inbox.try_recv() {
                            Ok(Command::Input(bytes)) => {
                                pending = Some(bytes);
                                offset = 0;
                                worked = true;
                            }
                            Ok(Command::Resize(size)) => {
                                if master.resize(size).is_ok() {
                                    lock_unpoisoned(&worker_output).size = size;
                                }
                                worked = true;
                            }
                            Err(mpsc::TryRecvError::Empty) => {}
                            Err(mpsc::TryRecvError::Disconnected) => {
                                worker_stop.store(true, Ordering::Release);
                                continue;
                            }
                        }
                    }
                    if !worked {
                        thread::sleep(TICK);
                    }
                };
                // The child can exit between a nonblocking read and try_wait.
                #[cfg(unix)]
                drain(&mut reader, &worker_output);
                #[cfg(windows)]
                {
                    drop((writer, master));
                    if let Some(reader_thread) = output_reader {
                        while !reader_thread.is_finished() {
                            drain_channel(&reader_receiver, &worker_output);
                            thread::sleep(TICK);
                        }
                        let _ = reader_thread.join();
                    }
                    while drain_channel(&reader_receiver, &worker_output) {}
                }
                #[cfg(unix)]
                drop((writer, reader, master));
                lock_unpoisoned(&worker_output).exit = Some((code, Instant::now()));
            })?;
        let pid = ready.recv().map_err(io::Error::other)??;
        Ok(Self {
            id: uuid::Uuid::new_v4().to_string(),
            pid,
            flow: spec.flow,
            command,
            output,
            commands,
            stop,
        })
    }

    pub(crate) fn info(&self) -> Info {
        let output = lock_unpoisoned(&self.output);
        Info {
            id: self.id.clone(),
            pid: self.pid,
            cmd: self.command.clone(),
            rows: output.size.rows,
            cols: output.size.cols,
            len: output.end,
            exit: output.exit.map(|(code, _)| code),
        }
    }

    pub(crate) fn finished(&self) -> Option<Instant> {
        lock_unpoisoned(&self.output).exit.map(|(_, time)| time)
    }

    pub(crate) fn has_offset(&self, next: u64) -> bool {
        next <= lock_unpoisoned(&self.output).end
    }

    pub(crate) fn event(&self, next: u64, limit: usize) -> Option<Event> {
        let output = lock_unpoisoned(&self.output);
        let start = output.end - output.retained.len() as u64;
        let offset = next.max(start);
        if offset >= output.end {
            return output.exit.map(|(code, _)| Event::Exit(code));
        }
        if limit == 0 {
            return None;
        }
        let from = (offset - start) as usize;
        let to = from.saturating_add(limit).min(output.retained.len());
        Some(Event::Output(
            offset,
            output.retained.range(from..to).copied().collect(),
        ))
    }

    pub(crate) fn input(&self, bytes: Vec<u8>) -> io::Result<()> {
        self.enqueue(Command::Input(bytes))
    }

    pub(crate) fn resize(&self, size: PtySize) -> io::Result<()> {
        self.enqueue(Command::Resize(size))
    }

    fn enqueue(&self, command: Command) -> io::Result<()> {
        self.commands
            .try_send(command)
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => io::Error::other("terminal input queue is full"),
                mpsc::TrySendError::Disconnected(_) => io::Error::other("terminal has exited"),
            })
    }

    pub(crate) fn kill(&self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[cfg(test)]
#[path = "pty_resume_tests.rs"]
mod resume_tests;

impl Drop for Session {
    fn drop(&mut self) {
        self.kill();
    }
}

fn drain(reader: &mut dyn Read, target: &Mutex<Output>) -> bool {
    let mut chunk = [0; 8192];
    let mut total = 0;
    while total < PUMP_BYTES {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
                let mut output = lock_unpoisoned(target);
                let excess = (output.retained.len() + count).saturating_sub(HISTORY_BYTES);
                output.retained.drain(..excess);
                output.retained.extend(chunk.iter().take(count).copied());
                output.end = output.end.saturating_add(count as u64);
                total += count;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            // Linux reports EIO when the last slave closes.
            Err(_) => break,
        }
    }
    total > 0
}

#[cfg(windows)]
fn drain_channel(receiver: &mpsc::Receiver<Vec<u8>>, target: &Mutex<Output>) -> bool {
    let mut worked = false;
    while let Ok(bytes) = receiver.try_recv() {
        record_output(target, &bytes);
        worked = true;
    }
    worked
}

#[cfg(windows)]
fn record_output(target: &Mutex<Output>, bytes: &[u8]) {
    let mut output = lock_unpoisoned(target);
    let excess = (output.retained.len() + bytes.len()).saturating_sub(HISTORY_BYTES);
    output.retained.drain(..excess);
    output.retained.extend(bytes.iter().copied());
    output.end = output.end.saturating_add(bytes.len() as u64);
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn default_shell() -> io::Result<String> {
    #[cfg(unix)]
    {
        match std::env::var("SHELL") {
            Ok(shell) if !shell.trim().is_empty() => Ok(shell),
            _ => Ok("/bin/sh".into()),
        }
    }
    #[cfg(windows)]
    {
        for shell in ["pwsh.exe", "powershell.exe", "cmd.exe"] {
            if let Some(path) = find_in_path(shell) {
                return Ok(path.to_string_lossy().into_owned());
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no supported Windows shell was found",
        ))
    }
}

fn default_home() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        dirs::home_dir()
    }
    #[cfg(unix)]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .or_else(dirs::home_dir)
    }
}

#[cfg(windows)]
fn find_in_path(executable: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        let candidate = directory.join(executable);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
