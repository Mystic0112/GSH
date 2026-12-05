use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use fs2::FileExt;
use serde::{Deserialize, Serialize};

use crate::PairingTicket;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("invalid link state: {0}")]
    InvalidState(#[from] serde_json::Error),
    #[error("pairing ticket is invalid, expired, or already consumed")]
    PairingRejected,
    #[error("device is not authorized")]
    DeviceMissing,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AuthorizedDevice {
    pub node_id: String,
    pub name: String,
    pub paired_at: u64,
    pub last_seen: u64,
}

#[derive(Clone)]
pub struct LinkStore {
    dir: PathBuf,
}

#[derive(Default, Deserialize, Serialize)]
struct State {
    devices: Vec<AuthorizedDevice>,
    pending: Vec<PairingTicket>,
}

impl LinkStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn issue(&self, ticket: &PairingTicket) -> Result<(), StoreError> {
        self.with_state_mut(|state| {
            state.pending.retain(|issued| issued.expires_at > now());
            state.pending.push(ticket.clone());
            Ok(())
        })
    }

    /// Atomically consumes a ticket issued for this host and records the authenticated peer.
    pub fn authorize(
        &self,
        host_id: &str,
        node_id: &str,
        secret: &str,
        name: &str,
    ) -> Result<(), StoreError> {
        self.with_state_mut(|state| {
            let time = now();
            state.pending.retain(|ticket| ticket.expires_at > time);
            let Some(index) = state.pending.iter().position(|ticket| {
                ticket.node_id == host_id && crate::pairing::secret_matches(&ticket.secret, secret)
            }) else {
                return Err(StoreError::PairingRejected);
            };
            state.pending.remove(index);
            if let Some(device) = state.devices.iter_mut().find(|d| d.node_id == node_id) {
                device.last_seen = time;
                device.name = name.to_owned();
            } else {
                state.devices.push(AuthorizedDevice {
                    node_id: node_id.to_owned(),
                    name: name.to_owned(),
                    paired_at: time,
                    last_seen: time,
                });
            }
            Ok(())
        })
    }

    pub fn devices(&self) -> Result<Vec<AuthorizedDevice>, StoreError> {
        self.with_state(|state| Ok(state.devices))
    }

    pub fn is_authorized(&self, node_id: &str) -> Result<bool, StoreError> {
        self.with_state(|state| Ok(state.devices.iter().any(|device| device.node_id == node_id)))
    }

    pub fn revoke(&self, node_id: &str) -> Result<(), StoreError> {
        self.with_state_mut(|state| {
            let previous = state.devices.len();
            state.devices.retain(|device| device.node_id != node_id);
            if previous == state.devices.len() {
                return Err(StoreError::DeviceMissing);
            }
            Ok(())
        })
    }

    fn with_state<T>(
        &self,
        f: impl FnOnce(State) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let (_lock, path) = self.locked_path(false)?;
        let state = read_state(&path)?;
        f(state)
    }

    fn with_state_mut<T>(
        &self,
        f: impl FnOnce(&mut State) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let (_lock, path) = self.locked_path(true)?;
        let mut state = read_state(&path)?;
        let result = f(&mut state)?;
        let bytes = serde_json::to_vec(&state)?;
        let temp = path.with_extension("json.tmp");
        let mut options = OpenOptions::new();
        options.create(true).truncate(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&temp)?;
        use std::io::Write;
        let mut file = file;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(temp, path)?;
        Ok(result)
    }

    fn locked_path(&self, exclusive: bool) -> Result<(File, PathBuf), StoreError> {
        fs::create_dir_all(&self.dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))?;
        }
        let lock_path = self.dir.join("devices.lock");
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options.open(lock_path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            // SAFETY: geteuid has no preconditions and reads the current process uid.
            let uid = unsafe { libc::geteuid() };
            let metadata = lock.metadata()?;
            if !metadata.is_file() || metadata.uid() != uid || metadata.mode() & 0o777 != 0o600 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "link lock must be a user-owned regular file with mode 0600",
                )
                .into());
            }
            lock.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        if exclusive {
            FileExt::lock_exclusive(&lock)?;
        } else {
            FileExt::lock_shared(&lock)?;
        }
        Ok((lock, self.dir.join("devices.json")))
    }
}

fn read_state(path: &Path) -> Result<State, StoreError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    match options.open(path) {
        Ok(mut file) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                // SAFETY: geteuid has no preconditions and reads the current process uid.
                let uid = unsafe { libc::geteuid() };
                let metadata = file.metadata()?;
                if !metadata.is_file() || metadata.uid() != uid || metadata.mode() & 0o777 != 0o600
                {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "link state must be a user-owned regular file with mode 0600",
                    )
                    .into());
                }
            }
            let mut bytes = Vec::new();
            use std::io::Read;
            file.read_to_end(&mut bytes)?;
            Ok(serde_json::from_slice(&bytes)?)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(State::default()),
        Err(error) => Err(error.into()),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn pairing_secret_is_single_use_and_authorizes_device() {
        let temp = tempfile::tempdir().unwrap();
        let store = LinkStore::new(temp.path().to_owned());
        let ticket = PairingTicket::new("host".to_owned(), Duration::from_secs(60)).unwrap();
        store.issue(&ticket).unwrap();
        store
            .authorize("host", "peer", &ticket.secret, "phone")
            .unwrap();
        assert!(matches!(
            store.authorize("host", "other", &ticket.secret, "tablet"),
            Err(StoreError::PairingRejected)
        ));
        assert_eq!(store.devices().unwrap().len(), 1);
    }

    #[test]
    fn pairing_ticket_is_scoped_to_the_host_and_consumed_even_for_a_known_peer() {
        let temp = tempfile::tempdir().unwrap();
        let store = LinkStore::new(temp.path().to_owned());
        let ticket = PairingTicket::new("mobile".into(), Duration::from_secs(60)).unwrap();
        store.issue(&ticket).unwrap();
        assert!(store
            .authorize("proxy", "peer", &ticket.secret, "phone")
            .is_err());
        store
            .authorize("mobile", "peer", &ticket.secret, "phone")
            .unwrap();
        let renewal = PairingTicket::new("mobile".into(), Duration::from_secs(60)).unwrap();
        store.issue(&renewal).unwrap();
        store
            .authorize("mobile", "peer", &renewal.secret, "phone")
            .unwrap();
        assert!(store
            .authorize("mobile", "other", &renewal.secret, "tablet")
            .is_err());
    }

    #[test]
    fn revoked_device_is_removed_from_authorized_list() {
        let temp = tempfile::tempdir().unwrap();
        let store = LinkStore::new(temp.path().to_owned());
        let ticket = PairingTicket::new("host".to_owned(), Duration::from_secs(60)).unwrap();
        store.issue(&ticket).unwrap();
        store
            .authorize("host", "peer", &ticket.secret, "phone")
            .unwrap();
        store.revoke("peer").unwrap();
        assert!(store.devices().unwrap().is_empty());
        assert!(matches!(
            store.revoke("peer"),
            Err(StoreError::DeviceMissing)
        ));
        assert!(matches!(
            store.authorize("host", "peer", "", "phone"),
            Err(StoreError::PairingRejected)
        ));
    }

    #[test]
    fn expired_pending_ticket_cannot_authorize_a_device() {
        let temp = tempfile::tempdir().unwrap();
        let store = LinkStore::new(temp.path().to_owned());
        let state = State {
            devices: Vec::new(),
            pending: vec![PairingTicket {
                node_id: "host".to_owned(),
                secret: "old-secret".to_owned(),
                expires_at: 1,
                addresses: Vec::new(),
            }],
        };
        let state_path = temp.path().join("devices.json");
        fs::write(&state_path, serde_json::to_vec(&state).unwrap()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&state_path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(matches!(
            store.authorize("host", "peer", "old-secret", "phone"),
            Err(StoreError::PairingRejected)
        ));
    }
}
