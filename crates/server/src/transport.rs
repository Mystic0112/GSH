use std::io::{self, Read, Write};

#[cfg(unix)]
use std::{
    fs::{self, File, OpenOptions},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
};
#[cfg(windows)]
use std::{
    fs::{self, OpenOptions},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub enum LocalStream {
    #[cfg(unix)]
    Unix(UnixStream),
    #[cfg(windows)]
    Tcp(TcpStream),
}

impl LocalStream {
    pub(crate) fn try_clone(&self) -> io::Result<Self> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => Ok(Self::Unix(stream.try_clone()?)),
            #[cfg(windows)]
            Self::Tcp(stream) => Ok(Self::Tcp(stream.try_clone()?)),
        }
    }

    pub(crate) fn set_timeouts(
        &self,
        read: Option<std::time::Duration>,
        write: Option<std::time::Duration>,
    ) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => {
                stream.set_read_timeout(read)?;
                stream.set_write_timeout(write)
            }
            #[cfg(windows)]
            Self::Tcp(stream) => {
                stream.set_read_timeout(read)?;
                stream.set_write_timeout(write)
            }
        }
    }
}

impl Read for LocalStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.read(buf),
            #[cfg(windows)]
            Self::Tcp(stream) => stream.read(buf),
        }
    }
}

impl Write for LocalStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.write(buf),
            #[cfg(windows)]
            Self::Tcp(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.flush(),
            #[cfg(windows)]
            Self::Tcp(stream) => stream.flush(),
        }
    }
}

pub struct LocalConnection {
    pub stream: LocalStream,
    /// Envie este valor como `tok` no primeiro `hello` quando estiver presente.
    pub token: Option<String>,
}

#[cfg(any(windows, test))]
#[derive(serde::Serialize, serde::Deserialize)]
struct Rendezvous {
    v: u8,
    port: u16,
    token: String,
}

pub(crate) struct Accepted {
    pub stream: LocalStream,
    pub token: Option<String>,
}

pub(crate) struct Listener {
    #[cfg(unix)]
    inner: UnixListener,
    #[cfg(windows)]
    inner: TcpListener,
    path: PathBuf,
    #[cfg(unix)]
    identity: (u64, u64),
    #[cfg(unix)]
    _lock: File,
    #[cfg(windows)]
    token: String,
}

impl Listener {
    pub(crate) fn bind(path: &Path) -> io::Result<Self> {
        #[cfg(unix)]
        {
            if !path.is_absolute() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "socket path must be absolute",
                ));
            }
            let parent = path.parent().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "socket parent is missing")
            })?;
            let mut directory_builder = fs::DirBuilder::new();
            directory_builder
                .mode(0o700)
                .recursive(true)
                .create(parent)?;
            let directory = fs::symlink_metadata(parent)?;
            // SAFETY: geteuid has no preconditions and only reads the process credential.
            let uid = unsafe { libc::geteuid() };
            if !directory.is_dir()
                || directory.file_type().is_symlink()
                || directory.uid() != uid
                || directory.mode() & 0o077 != 0
            {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "socket directory must be private and user-owned",
                ));
            }
            let file_name = path.file_name().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "socket file name is missing")
            })?;
            let mut lock_name = file_name.to_os_string();
            lock_name.push(".lock");
            let lock_path = parent.join(lock_name);
            let lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(lock_path)?;
            let lock_metadata = lock.metadata()?;
            if !lock_metadata.is_file()
                || lock_metadata.uid() != uid
                || lock_metadata.mode() & 0o777 != 0o600
            {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "invalid server lock file",
                ));
            }
            // SAFETY: lock owns a live file descriptor and flock only changes its advisory lock.
            if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "gsh-server is already running",
                ));
            }
            match fs::symlink_metadata(path) {
                Ok(metadata) if metadata.file_type().is_socket() && metadata.uid() == uid => {
                    match UnixStream::connect(path) {
                        Ok(_) => {
                            return Err(io::Error::new(
                                io::ErrorKind::AddrInUse,
                                "gsh-server is already running",
                            ))
                        }
                        Err(error)
                            if error.kind() == io::ErrorKind::ConnectionRefused
                                || error.kind() == io::ErrorKind::NotFound =>
                        {
                            fs::remove_file(path)?
                        }
                        Err(error) => return Err(error),
                    }
                }
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "socket path is occupied",
                    ))
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let inner = UnixListener::bind(path)?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
            inner.set_nonblocking(true)?;
            let metadata = fs::symlink_metadata(path)?;
            let identity = (metadata.dev(), metadata.ino());
            Ok(Self {
                inner,
                path: path.to_owned(),
                identity,
                _lock: lock,
            })
        }
        #[cfg(windows)]
        {
            if !path.is_absolute() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "rendezvous path must be absolute",
                ));
            }
            let parent = path.parent().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "rendezvous parent is missing")
            })?;
            fs::create_dir_all(parent)?;
            match fs::symlink_metadata(path) {
                Ok(metadata) if metadata.is_file() => {
                    let old = rendezvous_from_slice(&fs::read(path)?)?;
                    if TcpStream::connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, old.port)).is_ok()
                    {
                        return Err(io::Error::new(
                            io::ErrorKind::AddrInUse,
                            "gsh-server is already running",
                        ));
                    }
                    fs::remove_file(path)?;
                }
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "rendezvous path is occupied",
                    ))
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let inner = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))?;
            inner.set_nonblocking(true)?;
            let port = inner.local_addr()?.port();
            let mut random = [0u8; 32];
            getrandom::fill(&mut random).map_err(io::Error::other)?;
            let token = encode_hex(&random);
            let rendezvous = Rendezvous {
                v: 1,
                port,
                token: token.clone(),
            };
            let encoded = serde_json::to_vec(&rendezvous).map_err(io::Error::other)?;
            let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
            if let Err(error) = file.write_all(&encoded).and_then(|()| file.sync_all()) {
                drop(file);
                let _ = fs::remove_file(path);
                return Err(error);
            }
            Ok(Self {
                inner,
                path: path.to_owned(),
                token,
            })
        }
    }

    pub(crate) fn accept(&self) -> io::Result<Accepted> {
        #[cfg(unix)]
        {
            self.inner.accept().map(|(stream, _)| Accepted {
                stream: LocalStream::Unix(stream),
                token: None,
            })
        }
        #[cfg(windows)]
        {
            self.inner.accept().map(|(stream, _)| Accepted {
                stream: LocalStream::Tcp(stream),
                token: Some(self.token.clone()),
            })
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        #[cfg(unix)]
        if fs::symlink_metadata(&self.path)
            .is_ok_and(|metadata| (metadata.dev(), metadata.ino()) == self.identity)
        {
            let _ = fs::remove_file(&self.path);
        }
        #[cfg(windows)]
        if let Ok(contents) = fs::read(&self.path) {
            if rendezvous_from_slice(&contents).is_ok_and(|entry| entry.token == self.token) {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}

/// Conecta ao endpoint anunciado pelo servidor nesta máquina.
/// Em Windows, o chamador deve incluir `token` no primeiro `hello`.
pub fn connect_local() -> io::Result<LocalStream> {
    authenticate(connect_local_transport()?)
}

pub fn connect_local_transport() -> io::Result<LocalConnection> {
    let path = default_endpoint_path()?;
    connect_at(&path)
}

pub fn connect_at(path: &Path) -> io::Result<LocalConnection> {
    #[cfg(unix)]
    {
        Ok(LocalConnection {
            stream: LocalStream::Unix(UnixStream::connect(path)?),
            token: None,
        })
    }
    #[cfg(windows)]
    {
        let entry = rendezvous_from_slice(&fs::read(path)?)?;
        let stream = TcpStream::connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, entry.port))?;
        Ok(LocalConnection {
            stream: LocalStream::Tcp(stream),
            token: Some(entry.token),
        })
    }
}

fn authenticate(mut connection: LocalConnection) -> io::Result<LocalStream> {
    use std::io::{BufRead, BufReader};
    connection.stream.set_timeouts(
        Some(std::time::Duration::from_secs(5)),
        Some(std::time::Duration::from_secs(5)),
    )?;
    let mut hello = serde_json::json!({"t":"hello", "v": crate::protocol::VERSION, "client":"gsh-server-rust", "loc":true});
    if let Some(token) = connection.token.take() {
        if let Some(object) = hello.as_object_mut() {
            object.insert("tok".into(), serde_json::Value::String(token));
        }
    }
    let mut bytes = serde_json::to_vec(&hello).map_err(io::Error::other)?;
    bytes.push(b'\n');
    connection.stream.write_all(&bytes)?;
    let cloned = connection.stream.try_clone()?;
    let mut reader = BufReader::new(cloned);
    let mut frame = Vec::new();
    let count = (&mut reader)
        .take(64 * 1024 + 1)
        .read_until(b'\n', &mut frame)?;
    if count == 0 || count > 64 * 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid server handshake response",
        ));
    }
    let response: serde_json::Value = serde_json::from_slice(&frame).map_err(io::Error::other)?;
    if response.get("t").and_then(serde_json::Value::as_str) != Some("hello.ack")
        || response.get("v").and_then(serde_json::Value::as_u64)
            != Some(u64::from(crate::protocol::VERSION))
    {
        let code = response
            .get("code")
            .and_then(serde_json::Value::as_str)
            .map_or("handshake_failed", |value| value);
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            code.to_owned(),
        ));
    }
    connection.stream.set_timeouts(None, None)?;
    Ok(connection.stream)
}

pub fn default_endpoint_path() -> io::Result<PathBuf> {
    #[cfg(unix)]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .or_else(dirs::home_dir)
            .ok_or_else(|| io::Error::other("home directory is unavailable"))?;
        Ok(home.join(".gsh/gsh-server.sock"))
    }
    #[cfg(windows)]
    {
        let home = dirs::home_dir()
            .ok_or_else(|| io::Error::other("user profile directory is unavailable"))?;
        Ok(home.join(".gsh").join("gsh-server.sock"))
    }
}

#[cfg(any(windows, test))]
fn rendezvous_from_slice(contents: &[u8]) -> io::Result<Rendezvous> {
    let entry: Rendezvous = serde_json::from_slice(contents)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid rendezvous file"))?;
    if entry.v != 1 || entry.port == 0 || !valid_token(&entry.token) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid rendezvous file",
        ));
    }
    Ok(entry)
}

#[cfg(any(windows, test))]
fn valid_token(token: &str) -> bool {
    token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(windows)]
fn encode_hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let high = match byte >> 4 {
            0..=9 => char::from(b'0' + (byte >> 4)),
            10..=15 => char::from(b'a' + (byte >> 4) - 10),
            _ => '0',
        };
        let low_nibble = byte & 0x0f;
        let low = match low_nibble {
            0..=9 => char::from(b'0' + low_nibble),
            10..=15 => char::from(b'a' + low_nibble - 10),
            _ => '0',
        };
        output.push(high);
        output.push(low);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_reads_rendezvous() {
        let token = "ab".repeat(32);
        let encoded = serde_json::json!({"v":1,"port":43210,"token":token});
        let bytes = serde_json::to_vec(&encoded).expect("serialize rendezvous");
        let decoded = rendezvous_from_slice(&bytes).expect("valid rendezvous");
        assert_eq!(decoded.port, 43210);
        assert_eq!(decoded.token, "ab".repeat(32));
        assert!(rendezvous_from_slice(br#"{"v":1,"port":0,"token":"x"}"#).is_err());
    }

    #[test]
    fn user_data_endpoint_path_has_platform_location() {
        let path = default_endpoint_path().expect("endpoint path");
        assert!(path.ends_with("gsh-server.sock"));
        #[cfg(windows)]
        assert_eq!(
            path.parent().and_then(Path::file_name),
            Some(std::ffi::OsStr::new(".gsh"))
        );
        #[cfg(unix)]
        assert!(path.ends_with(".gsh/gsh-server.sock"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_endpoint_uses_loopback_and_32_byte_rendezvous_token() {
        let directory = tempfile::tempdir().expect("temporary data directory");
        let path = directory.path().join("gsh-server.sock");
        let listener = Listener::bind(&path).expect("bind local endpoint");
        assert!(listener
            .inner
            .local_addr()
            .expect("listener address")
            .ip()
            .is_loopback());
        let entry = rendezvous_from_slice(&fs::read(&path).expect("rendezvous contents"))
            .expect("valid rendezvous");
        assert_eq!(entry.token.len(), 64);
        let connection = connect_at(&path).expect("connect local endpoint");
        assert_eq!(connection.token.as_deref(), Some(entry.token.as_str()));
    }
}
