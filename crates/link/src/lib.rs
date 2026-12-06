#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod mobile;
mod pairing;
mod proxy;
mod store;

use std::{io, path::PathBuf, time::Duration};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use iroh::{endpoint::presets, Endpoint, EndpointAddr, EndpointId, SecretKey};
use qrcode::{render::unicode::Dense1x2, Color, QrCode};

pub use mobile::{MobileEndpoint, MOBILE_ALPN, MOBILE_UNAUTHORIZED};
pub use pairing::{PairingTicket, TicketError};
pub use store::{AuthorizedDevice, LinkStore};

const ALPN: &[u8] = b"gsh/link/1";
const TICKET_LIFETIME: Duration = Duration::from_secs(10 * 60);
pub const HELP: &str = "Usage: gsh link <serve|pair|devices|revoke <id>|connect <ticket>>\n  serve                 accept authorized links and print a pairing ticket and QR\n  pair                  create a one-use pairing ticket\n  devices               list authorized devices\n  revoke <id>           revoke an authorized device\n  connect <ticket>      open a local TCP proxy to the ticket's GSH server";

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Ticket(#[from] TicketError),
    #[error("{0}")]
    Store(#[from] store::StoreError),
    #[error("link endpoint failed: {0}")]
    Endpoint(String),
}

/// Runs a peer listener for the local GSH server and prints a pairing ticket and QR.
pub fn serve() -> Result<(), LinkError> {
    LinkListener::new(data_dir()?).run()
}

/// Owns the iroh endpoint that accepts authorized devices.
pub struct LinkListener {
    data_dir: PathBuf,
}

impl LinkListener {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    pub fn run(&self) -> Result<(), LinkError> {
        #[cfg(not(target_os = "linux"))]
        {
            let _ = &self.data_dir;
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "link hosting requires the Linux gsh-server Unix socket; Windows rendezvous is unavailable",
            )
            .into());
        }
        #[cfg(target_os = "linux")]
        {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            runtime.block_on(serve_async(self.data_dir.clone()))
        }
    }
}

#[cfg(target_os = "linux")]
async fn serve_async(dir: PathBuf) -> Result<(), LinkError> {
    let key = load_or_create_key(&identity_key_path(&dir))?;
    let endpoint = Endpoint::builder(presets::N0)
        .secret_key(key)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .map_err(|error| LinkError::Endpoint(error.to_string()))?;
    endpoint.online().await;
    let ticket = create_ticket(&dir, endpoint.id())?;
    println!("Pairing ticket: {}", ticket.encode()?);
    println!("{}", ticket.qr_terminal()?);

    let store = LinkStore::new(dir);
    let host_id = endpoint.id().to_string();
    while let Some(incoming) = endpoint.accept().await {
        let store = store.clone();
        let host_id = host_id.clone();
        tokio::spawn(async move {
            let Ok(accepting) = incoming.accept() else {
                return;
            };
            let Ok(connection) = accepting.await else {
                return;
            };
            if connection.alpn() != ALPN {
                connection.close(0u32.into(), b"unsupported protocol");
                return;
            }
            let peer = connection.remote_id().to_string();
            loop {
                let accepted = connection.accept_bi().await.ok();
                let Some((mut send, mut recv)) = accepted else {
                    return;
                };
                let line = match read_line(&mut recv).await {
                    Ok(line) => line,
                    Err(_) => {
                        connection.close(0u32.into(), b"invalid link handshake");
                        return;
                    }
                };
                if line.starts_with("PAIR ") {
                    let Ok((secret, name)) = pairing_request(&line, &peer) else {
                        connection.close(0u32.into(), b"invalid pairing request");
                        return;
                    };
                    if store.authorize(&host_id, &peer, &secret, &name).is_err()
                        && !matches!(store.is_authorized(&peer), Ok(true))
                    {
                        connection.close(0u32.into(), b"pairing required or revoked");
                        return;
                    }
                    if tokio::io::AsyncWriteExt::write_all(&mut send, b"OK\n")
                        .await
                        .is_err()
                        || send.finish().is_err()
                    {
                        return;
                    }
                    continue;
                }
                if line != "PROXY" || !matches!(store.is_authorized(&peer), Ok(true)) {
                    connection.close(0u32.into(), b"pairing required or revoked");
                    return;
                }
                tokio::spawn(async move {
                    if let Err(error) = proxy::bridge_to_server(send, recv).await {
                        eprintln!("gsh link: proxy failed: {error}");
                    }
                });
            }
        });
    }
    Ok(())
}

/// Creates and stores a one-use ticket for the currently running identity.
pub fn pair() -> Result<(), LinkError> {
    let dir = data_dir()?;
    let key = load_or_create_key(&identity_key_path(&dir))?;
    let id = key.public();
    let ticket = create_ticket(&dir, id)?;
    let encoded = ticket.encode()?;
    println!("Pairing ticket: {encoded}");
    println!("{}", ticket.qr_terminal()?);
    Ok(())
}

/// Shows authorized peers as a stable text list.
pub fn devices() -> Result<String, LinkError> {
    let store = LinkStore::new(data_dir()?);
    let rows = store.devices()?;
    let mut output = String::from("NODE ID\tNAME\tPAIRED AT (UNIX)\tLAST SEEN (UNIX)\n");
    for device in rows {
        output.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            device.node_id, device.name, device.paired_at, device.last_seen
        ));
    }
    Ok(output)
}

pub fn revoke(node_id: &str) -> Result<(), LinkError> {
    LinkStore::new(data_dir()?).revoke(node_id)?;
    Ok(())
}

/// Accepts local TCP clients and forwards each one to the peer's terminal socket.
pub fn connect(encoded_ticket: &str) -> Result<(), LinkError> {
    LinkDialer::new(encoded_ticket, data_dir()?)?.run()
}

/// Owns a ticket and the temporary loopback TCP proxy for one peer.
pub struct LinkDialer {
    ticket: PairingTicket,
    data_dir: PathBuf,
}

impl LinkDialer {
    pub fn new(encoded_ticket: &str, data_dir: PathBuf) -> Result<Self, LinkError> {
        let ticket = PairingTicket::decode(encoded_ticket)?;
        Ok(Self { ticket, data_dir })
    }

    pub fn run(&self) -> Result<(), LinkError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?;
        runtime.block_on(connect_async(self.ticket.clone(), self.data_dir.clone()))
    }
}

async fn connect_async(ticket: PairingTicket, dir: PathBuf) -> Result<(), LinkError> {
    let remote: EndpointId = ticket
        .node_id
        .parse()
        .map_err(|error: iroh::KeyParsingError| LinkError::Endpoint(error.to_string()))?;
    let key = load_or_create_key(&identity_key_path(&dir))?;
    let endpoint = Endpoint::builder(presets::N0)
        .secret_key(key)
        .bind()
        .await
        .map_err(|error| LinkError::Endpoint(error.to_string()))?;
    let connection = endpoint
        .connect(EndpointAddr::new(remote), ALPN)
        .await
        .map_err(|error| LinkError::Endpoint(error.to_string()))?;
    let (mut pairing_send, mut pairing_recv) = connection
        .open_bi()
        .await
        .map_err(|error| LinkError::Endpoint(error.to_string()))?;
    tokio::io::AsyncWriteExt::write_all(
        &mut pairing_send,
        format!(
            "PAIR {} {}\n",
            ticket.secret,
            URL_SAFE_NO_PAD.encode(local_device_name().as_bytes())
        )
        .as_bytes(),
    )
    .await?;
    pairing_send
        .finish()
        .map_err(|error| LinkError::Endpoint(error.to_string()))?;
    let response = read_line(&mut pairing_recv).await?;
    if response != "OK" {
        return Err(LinkError::Endpoint(
            "remote peer rejected pairing".to_owned(),
        ));
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    println!("Local proxy listening on 127.0.0.1:{port}");
    loop {
        let (socket, _) = listener.accept().await?;
        let connection = connection.clone();
        tokio::spawn(async move {
            let result = async {
                let (mut send, recv) = connection.open_bi().await?;
                tokio::io::AsyncWriteExt::write_all(&mut send, b"PROXY\n").await?;
                proxy::bridge(socket, send, recv).await
            }
            .await;
            if let Err(error) = result {
                eprintln!("gsh link: local proxy failed: {error}");
            }
        });
    }
}

async fn read_line(stream: &mut iroh::endpoint::RecvStream) -> io::Result<String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if line.len() >= 256 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "link handshake line is too long",
            ));
        }
        let read =
            tokio::time::timeout_at(deadline, tokio::io::AsyncReadExt::read(stream, &mut byte))
                .await
                .map_err(|_| {
                    io::Error::new(io::ErrorKind::TimedOut, "link handshake timed out")
                })??;
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "link handshake closed early",
            ));
        }
        if byte.first().copied() == Some(b'\n') {
            return String::from_utf8(line)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid link handshake"));
        }
        line.extend_from_slice(&byte);
    }
}

fn pairing_request(line: &str, peer: &str) -> io::Result<(String, String)> {
    let (secret, encoded_name) = line
        .strip_prefix("PAIR ")
        .and_then(|pairing| pairing.split_once(' '))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid pairing request"))?;
    let name = URL_SAFE_NO_PAD
        .decode(encoded_name)
        .ok()
        .and_then(|value| String::from_utf8(value).ok())
        .map(|value| clean_device_name(&value))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| peer.to_owned());
    Ok((secret.to_owned(), name))
}

fn local_device_name() -> String {
    let raw = std::env::var("HOSTNAME")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_else(|| "GSH device".to_owned());
    let name = clean_device_name(&raw);
    if name.is_empty() {
        "GSH device".to_owned()
    } else {
        name
    }
}

fn clean_device_name(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(64)
        .collect()
}

pub fn run(args: &[String]) -> Result<Option<String>, LinkError> {
    match args.first().map(String::as_str) {
        Some("--help" | "-h" | "help") if args.len() == 1 => Ok(Some(format!("{HELP}\n"))),
        Some("serve") if args.len() == 1 => {
            serve()?;
            Ok(None)
        }
        Some("pair") if args.len() == 1 => {
            pair()?;
            Ok(None)
        }
        Some("devices") if args.len() == 1 => Ok(Some(devices()?)),
        Some("revoke") => {
            let id = args.get(1).ok_or_else(usage)?;
            if args.len() != 2 {
                return Err(usage());
            }
            revoke(id)?;
            Ok(Some(format!("Revoked {id}\n")))
        }
        Some("connect") => {
            let ticket = args.get(1).ok_or_else(usage)?;
            if args.len() != 2 {
                return Err(usage());
            }
            connect(ticket)?;
            Ok(None)
        }
        _ => Err(usage()),
    }
}

fn usage() -> LinkError {
    LinkError::Io(io::Error::new(
        io::ErrorKind::InvalidInput,
        "Usage: gsh link <serve|pair|devices|revoke <id>|connect <ticket>>",
    ))
}

fn data_dir() -> Result<PathBuf, LinkError> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("HOME is unset"))?;
    Ok(home.join(".gsh").join("link"))
}

fn load_or_create_key(path: &std::path::Path) -> Result<SecretKey, LinkError> {
    use std::fs::{self, OpenOptions};
    use std::io::{Read, Write};
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
        }
    }
    let mut read_options = OpenOptions::new();
    read_options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        read_options.custom_flags(libc::O_NOFOLLOW);
    }
    match read_options.open(path) {
        Ok(mut file) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let metadata = file.metadata()?;
                // SAFETY: geteuid has no preconditions and reads the current process uid.
                let uid = unsafe { libc::geteuid() };
                if !metadata.is_file() || metadata.uid() != uid || metadata.mode() & 0o777 != 0o600
                {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "identity key must be a user-owned regular file with mode 0600",
                    )
                    .into());
                }
            }
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            let key: [u8; 32] = bytes
                .try_into()
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid identity key"))?;
            Ok(SecretKey::from_bytes(&key))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut bytes = [0u8; 32];
            getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.custom_flags(libc::O_NOFOLLOW);
            }
            let mut file = match options.open(path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return load_or_create_key(path)
                }
                Err(error) => return Err(error.into()),
            };
            file.write_all(&bytes)?;
            file.sync_all()?;
            Ok(SecretKey::from_bytes(&bytes))
        }
        Err(error) => Err(error.into()),
    }
}

fn create_ticket(dir: &std::path::Path, node_id: EndpointId) -> Result<PairingTicket, LinkError> {
    let ticket = PairingTicket::new(node_id.to_string(), TICKET_LIFETIME)?;
    LinkStore::new(dir.to_owned()).issue(&ticket)?;
    Ok(ticket)
}

fn identity_key_path(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("identity.key")
}

impl PairingTicket {
    /// QR modules as rows, where `true` is a dark module.
    pub fn qr_modules(&self) -> Result<Vec<Vec<bool>>, LinkError> {
        let code =
            QrCode::new(self.encode()?).map_err(|error| LinkError::Endpoint(error.to_string()))?;
        let width = code.width();
        let colors = code.to_colors();
        let mut rows = Vec::with_capacity(width);
        for row in colors.chunks(width) {
            rows.push(row.iter().map(|color| *color == Color::Dark).collect());
        }
        Ok(rows)
    }

    /// QR code rendered using Unicode terminal blocks.
    pub fn qr_terminal(&self) -> Result<String, LinkError> {
        let code =
            QrCode::new(self.encode()?).map_err(|error| LinkError::Endpoint(error.to_string()))?;
        Ok(code.render::<Dense1x2>().quiet_zone(true).build())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_path_is_under_gsh_link_directory() {
        let path = identity_key_path(&PathBuf::from("/home/test/.gsh/link"));
        assert_eq!(
            path.parent(),
            Some(std::path::Path::new("/home/test/.gsh/link"))
        );
    }
}
