use std::{
    io::{self, ErrorKind},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant},
};

use crate::{protocol, pty::Session, transport::Listener};

const MAX_CONNECTIONS: usize = 16;
const MAX_SESSIONS: usize = 32;
const TICK: Duration = Duration::from_millis(30);

#[derive(Default)]
pub(crate) struct Sessions(Mutex<SessionSet>);

#[derive(Default)]
struct SessionSet {
    visible: Vec<Arc<Session>>,
    stopping: Vec<Arc<Session>>,
    shutting_down: bool,
}

impl Sessions {
    pub(crate) fn open(
        &self,
        spec: crate::pty::Open,
        local_client: bool,
    ) -> io::Result<Arc<Session>> {
        let mut sessions = lock_unpoisoned(&self.0);
        if sessions.shutting_down {
            return Err(io::Error::other("server is shutting down"));
        }
        sessions
            .stopping
            .retain(|session| session.finished().is_none());
        let replace = if sessions.visible.len() + sessions.stopping.len() >= MAX_SESSIONS {
            Some(
                sessions
                    .visible
                    .iter()
                    .enumerate()
                    .filter_map(|(index, session)| session.finished().map(|time| (time, index)))
                    .min()
                    .map(|(_, index)| index)
                    .ok_or_else(|| io::Error::other("terminal session limit reached"))?,
            )
        } else {
            None
        };
        let session = Arc::new(Session::open(spec, local_client)?);
        if let Some(index) = replace {
            sessions.visible.remove(index);
        }
        sessions.visible.push(session.clone());
        Ok(session)
    }

    pub(crate) fn with_sessions<T>(&self, f: impl FnOnce(&[Arc<Session>]) -> T) -> T {
        f(&lock_unpoisoned(&self.0).visible)
    }

    pub(crate) fn kill(&self, id: &str) -> bool {
        let mut sessions = lock_unpoisoned(&self.0);
        let Some(index) = sessions.visible.iter().position(|session| session.id == id) else {
            return false;
        };
        let session = sessions.visible.remove(index);
        session.kill();
        sessions
            .stopping
            .retain(|session| session.finished().is_none());
        if session.finished().is_none() {
            sessions.stopping.push(session);
        }
        true
    }

    fn has_live_session(&self) -> bool {
        let sessions = lock_unpoisoned(&self.0);
        sessions
            .visible
            .iter()
            .chain(&sessions.stopping)
            .any(|session| session.finished().is_none())
    }

    fn stop_all(&self) -> Vec<Arc<Session>> {
        let mut sessions = lock_unpoisoned(&self.0);
        sessions.shutting_down = true;
        sessions
            .visible
            .iter()
            .chain(&sessions.stopping)
            .map(|session| {
                session.kill();
                session.clone()
            })
            .collect()
    }
}

pub(crate) fn serve(
    path: &Path,
    exit_on_idle: Option<Duration>,
    idle_keeps_sessions: bool,
) -> io::Result<()> {
    let stop = Arc::new(AtomicBool::new(false));
    #[cfg(unix)]
    {
        signal_hook::flag::register(signal_hook::consts::SIGTERM, stop.clone())?;
        signal_hook::flag::register(signal_hook::consts::SIGINT, stop.clone())?;
    }
    #[cfg(windows)]
    {
        let signal_stop = stop.clone();
        ctrlc::set_handler(move || signal_stop.store(true, Ordering::Release))
            .map_err(io::Error::other)?;
    }
    let listener = Listener::bind(path)?;
    println!("gsh-server listening on {}", listener.path().display());
    let sessions = Arc::new(Sessions::default());
    let connections = Arc::new(AtomicUsize::new(0));
    let last_client = Arc::new(Mutex::new(Instant::now()));
    let result = loop {
        if stop.load(Ordering::Acquire) {
            break Ok(());
        }
        let idle_elapsed = connections.load(Ordering::Relaxed) == 0
            && exit_on_idle
                .filter(|duration| !duration.is_zero())
                .is_some_and(|duration| {
                    Instant::now().saturating_duration_since(*lock_unpoisoned(&last_client))
                        >= duration
                });
        if idle_elapsed && (!idle_keeps_sessions || !sessions.has_live_session()) {
            break Ok(());
        }
        match listener.accept() {
            Ok(accepted) if connections.load(Ordering::Relaxed) < MAX_CONNECTIONS => {
                connections.fetch_add(1, Ordering::Relaxed);
                *lock_unpoisoned(&last_client) = Instant::now();
                let permit = ConnectionPermit(connections.clone(), last_client.clone());
                let sessions = sessions.clone();
                let stop = stop.clone();
                if let Err(error) =
                    thread::Builder::new()
                        .name("gsh-client".into())
                        .spawn(move || {
                            let _permit = permit;
                            let _ = protocol::connect(accepted, &sessions, &stop);
                        })
                {
                    break Err(error);
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => thread::sleep(TICK),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => break Err(error),
        }
    };
    stop.store(true, Ordering::Release);
    let sessions = sessions.stop_all();
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until
        && (sessions.iter().any(|session| session.finished().is_none())
            || connections.load(Ordering::Relaxed) > 0)
    {
        thread::sleep(TICK);
    }
    result
}

struct ConnectionPermit(Arc<AtomicUsize>, Arc<Mutex<Instant>>);

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
        *lock_unpoisoned(&self.1) = Instant::now();
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
