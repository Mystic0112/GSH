//! Endpoint iroh móvel e autenticação pelo registro compartilhado de dispositivos.

use std::{fs, io, path::PathBuf, sync::Arc, time::Duration};

use iroh::{
    endpoint::{presets, Incoming, RecvStream, SendStream},
    Endpoint,
};
use tokio::{io::AsyncWriteExt, task::spawn_blocking, time::timeout};

use crate::{
    data_dir, load_or_create_key, pairing_request, read_line, LinkError, LinkStore, PairingTicket,
    TICKET_LIFETIME,
};

pub const MOBILE_ALPN: &[u8] = b"gsh/mobile/1";
pub const MOBILE_UNAUTHORIZED: u32 = 1;

#[derive(Clone)]
pub struct MobileEndpoint {
    endpoint: Endpoint,
    store: LinkStore,
    _lock: Arc<fs::File>,
}

impl MobileEndpoint {
    pub async fn bind() -> Result<Self, LinkError> {
        let dir = data_dir()?;
        Self::bind_in(dir).await
    }

    pub async fn bind_in(dir: PathBuf) -> Result<Self, LinkError> {
        let (key, lock, store) = spawn_blocking(move || {
            fs::create_dir_all(&dir)?;
            let lock = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(dir.join("mobile.lock"))?;
            fs2::FileExt::try_lock_exclusive(&lock)?;
            let key = load_or_create_key(&dir.join("mobile-identity.key"))?;
            Ok::<_, LinkError>((key, lock, LinkStore::new(dir)))
        })
        .await
        .map_err(io::Error::other)??;
        let endpoint = Endpoint::builder(presets::N0)
            .secret_key(key)
            .alpns(vec![MOBILE_ALPN.to_vec()])
            .bind()
            .await
            .map_err(endpoint_error)?;
        Ok(Self {
            endpoint,
            store,
            _lock: Arc::new(lock),
        })
    }

    pub fn node_id(&self) -> String {
        self.endpoint.id().to_string()
    }

    pub fn pairing_ticket(&self) -> Result<PairingTicket, LinkError> {
        if self.endpoint.is_closed() {
            return Err(
                io::Error::new(io::ErrorKind::NotConnected, "mobile endpoint closed").into(),
            );
        }
        let mut ticket = PairingTicket::new(self.node_id(), TICKET_LIFETIME)?;
        ticket.addresses = self.endpoint.addr().ip_addrs().copied().take(8).collect();
        self.store.issue(&ticket)?;
        Ok(ticket)
    }

    pub async fn accept(&self) -> Option<Incoming> {
        self.endpoint.accept().await
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }

    pub fn devices(&self) -> &LinkStore {
        &self.store
    }

    /// Accepts optional PAIR streams followed by a single authorized MOBILE stream.
    pub async fn open_mobile(
        &self,
        incoming: Incoming,
    ) -> Result<(String, SendStream, RecvStream), LinkError> {
        timeout(Duration::from_secs(15), self.handshake(incoming))
            .await
            .map_err(io::Error::other)?
    }

    async fn handshake(
        &self,
        incoming: Incoming,
    ) -> Result<(String, SendStream, RecvStream), LinkError> {
        let connection = incoming
            .accept()
            .map_err(endpoint_error)?
            .await
            .map_err(endpoint_error)?;
        let peer = connection.remote_id().to_string();
        let (mut send, mut recv) = connection.accept_bi().await.map_err(endpoint_error)?;
        let line = read_line(&mut recv).await?;
        let (send, recv) = if line.starts_with("PAIR ") {
            let (secret, name) = pairing_request(&line, &peer)?;
            let store = self.store.clone();
            let host = self.node_id();
            let device = peer.clone();
            let paired = spawn_blocking(move || store.authorize(&host, &device, &secret, &name))
                .await
                .map_err(io::Error::other)?;
            if matches!(paired, Err(crate::store::StoreError::PairingRejected)) {
                connection.close(MOBILE_UNAUTHORIZED.into(), b"");
            }
            paired?;
            AsyncWriteExt::write_all(&mut send, b"OK\n").await?;
            send.finish().map_err(endpoint_error)?;
            let (send, mut recv) = connection.accept_bi().await.map_err(endpoint_error)?;
            require_mobile(&read_line(&mut recv).await?)?;
            (send, recv)
        } else {
            require_mobile(&line)?;
            let store = self.store.clone();
            let device = peer.clone();
            if !spawn_blocking(move || store.is_authorized(&device))
                .await
                .map_err(io::Error::other)??
            {
                connection.close(MOBILE_UNAUTHORIZED.into(), b"");
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "mobile device not authorized",
                )
                .into());
            }
            (send, recv)
        };
        Ok((peer, send, recv))
    }
}

fn require_mobile(line: &str) -> io::Result<()> {
    if line == "MOBILE" {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid mobile handshake",
        ))
    }
}

fn endpoint_error(error: impl std::fmt::Display) -> LinkError {
    LinkError::Endpoint(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use iroh::{EndpointAddr, RelayMode};

    #[tokio::test]
    async fn qr_pairs_the_authenticated_iroh_identity_over_a_direct_address() {
        timeout(Duration::from_secs(12), async {
            let dir = tempfile::tempdir().unwrap();
            let host = MobileEndpoint::bind_in(dir.path().to_owned())
                .await
                .unwrap();
            let ticket = host.pairing_ticket().unwrap();
            let phone = Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .bind()
                .await
                .unwrap();
            let port = host
                .endpoint
                .bound_sockets()
                .iter()
                .find(|addr| addr.is_ipv4())
                .unwrap()
                .port();
            let addr = EndpointAddr::new(ticket.node_id.parse().unwrap())
                .with_ip_addr(([127, 0, 0, 1], port).into());
            let (server, client) = tokio::join!(
                async {
                    let incoming = host.accept().await.unwrap();
                    host.open_mobile(incoming).await.unwrap()
                },
                async {
                    let connection = phone.connect(addr, MOBILE_ALPN).await.unwrap();
                    let (mut send, mut recv) = connection.open_bi().await.unwrap();
                    let pairing = format!(
                        "PAIR {} {}\n",
                        ticket.secret,
                        URL_SAFE_NO_PAD.encode("My phone")
                    );
                    send.write_all(pairing.as_bytes()).await.unwrap();
                    send.finish().unwrap();
                    assert_eq!(read_line(&mut recv).await.unwrap(), "OK");
                    let (mut send, recv) = connection.open_bi().await.unwrap();
                    send.write_all(b"MOBILE\n").await.unwrap();
                    (send, recv)
                },
            );
            assert_eq!(server.0, phone.id().to_string());
            assert!(host.devices().is_authorized(&server.0).unwrap());
            assert_eq!(
                host.devices().devices().unwrap().first().unwrap().name,
                "My phone"
            );
            drop(client);
            drop(server);
            tokio::join!(host.close(), phone.close());
        })
        .await
        .unwrap();
    }
}
