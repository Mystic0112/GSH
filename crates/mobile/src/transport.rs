//! JSON-lines over the authenticated mobile iroh stream.

use std::time::Duration;

use gsh_link::LinkStore;
pub use gsh_link::MobileEndpoint;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    task::{spawn_blocking, JoinSet},
    time::{interval, timeout},
};

use crate::{
    decode_line, encode_line, protocol::MAX_LINE_BYTES, Client, HubError, MobileHub, MobileMessage,
};

const MAX_CONNECTIONS: usize = 32;
const REVOCATION_INTERVAL: Duration = Duration::from_secs(1);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// Serves sessions until the owning app closes the endpoint or cancels this future.
pub async fn serve_iroh(endpoint: &MobileEndpoint, hub: &MobileHub) {
    let mut sessions = JoinSet::new();
    loop {
        tokio::select! {
            incoming = endpoint.accept() => {
                let Some(incoming) = incoming else { break };
                if sessions.len() >= MAX_CONNECTIONS {
                    incoming.refuse();
                    continue;
                }
                let endpoint = endpoint.clone();
                let hub = hub.clone();
                sessions.spawn(async move {
                    let Ok((peer, send, recv)) = endpoint.open_mobile(incoming).await else { return };
                    let devices = endpoint.devices().clone();
                    let client = spawn_blocking({
                        let devices = devices.clone();
                        move || hub.connect_paired(&peer, &devices)
                    }).await;
                    if let Ok(Ok(client)) = client {
                        // Dropping either direction also ends this connection's subscriptions.
                        let _ = serve_session(client, devices, recv, send).await;
                    }
                });
            }
            _ = sessions.join_next(), if !sessions.is_empty() => {}
        }
    }
}

async fn serve_session(
    client: Client,
    devices: LinkStore,
    read: impl AsyncRead + Unpin,
    mut write: impl AsyncWrite + Unpin,
) -> Result<(), HubError> {
    let read_commands = async {
        let mut reader = BufReader::new(read);
        let mut line = String::new();
        loop {
            line.clear();
            let read = (&mut reader)
                .take((MAX_LINE_BYTES + 1) as u64)
                .read_line(&mut line)
                .await
                .map_err(stream_error)?;
            if read == 0 {
                return Ok(());
            }
            if read > MAX_LINE_BYTES || !line.ends_with('\n') {
                return Err(HubError::InvalidCommand);
            }
            let frame = decode_line(&line).map_err(stream_error)?;
            authorize(&devices, &client.device_id).await?;
            client.receive(frame.message)?;
        }
    };
    let write_events = async {
        loop {
            let event = client.subscriber.next_event().await?;
            let line = encode_line(MobileMessage::Event(event)).map_err(stream_error)?;
            if line.len() <= MAX_LINE_BYTES {
                timeout(WRITE_TIMEOUT, write.write_all(line.as_bytes()))
                    .await
                    .map_err(stream_error)?
                    .map_err(stream_error)?;
            }
        }
    };
    let check_revocation = async {
        let mut checks = interval(REVOCATION_INTERVAL);
        loop {
            checks.tick().await;
            authorize(&devices, &client.device_id).await?;
        }
    };
    tokio::select! {
        result = read_commands => result,
        result = write_events => result,
        result = check_revocation => result,
    }
}

async fn authorize(devices: &LinkStore, peer: &str) -> Result<(), HubError> {
    let devices = devices.clone();
    let peer = peer.to_owned();
    if matches!(
        spawn_blocking(move || devices.is_authorized(&peer)).await,
        Ok(Ok(true))
    ) {
        Ok(())
    } else {
        Err(HubError::Unauthorized)
    }
}

fn stream_error(error: impl std::fmt::Display) -> HubError {
    HubError::Stream(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;
    use gsh_link::PairingTicket;
    use std::io;
    use tokio::io::{duplex, split};

    #[tokio::test]
    async fn paired_session_echoes_ping_and_closes_after_revocation() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let store = LinkStore::new(temp.path().to_owned());
        let ticket = PairingTicket::new("host".into(), Duration::from_secs(60)).unwrap();
        store.issue(&ticket).unwrap();
        store
            .authorize("host", "phone", &ticket.secret, "phone")
            .unwrap();
        let (hub, _) = MobileHub::new();
        let client = hub.connect_paired("phone", &store).unwrap();
        let (server, mut phone) = duplex(4096);
        let (read, write) = split(server);
        let task = tokio::spawn(serve_session(client, store.clone(), read, write));

        let ping =
            encode_line(MobileMessage::Command(Command::Ping { nonce: "42".into() })).unwrap();
        phone.write_all(ping.as_bytes()).await?;
        let mut phone = BufReader::new(phone);
        let mut line = String::new();
        timeout(Duration::from_secs(2), phone.read_line(&mut line))
            .await
            .unwrap()?;
        assert_eq!(
            decode_line(&line).unwrap().message,
            MobileMessage::Event(crate::Event::Pong { nonce: "42".into() })
        );
        store.revoke("phone").unwrap();
        assert!(matches!(
            timeout(Duration::from_secs(3), task)
                .await
                .unwrap()
                .unwrap(),
            Err(HubError::Unauthorized)
        ));
        assert!(hub.connect_paired("phone", &store).is_err());
        Ok(())
    }
}
