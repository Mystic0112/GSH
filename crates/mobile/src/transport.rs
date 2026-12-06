//! JSON-lines over the authenticated mobile iroh stream.

use std::time::Duration;

use gsh_link::{LinkStore, MOBILE_UNAUTHORIZED};
pub use gsh_link::MobileEndpoint;
use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    task::{spawn_blocking, JoinSet},
    time::{interval, timeout},
};

use crate::{
    encode_line, read_async_frame, Client, HubError, MobileHub, MobileMessage, MAX_LINE_BYTES,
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
                    let Ok((peer, mut send, mut recv, connection)) = endpoint.open_mobile(incoming).await else { return };
                    let result = serve_paired_stream(
                        &hub, peer, endpoint.devices().clone(), &mut recv, &mut send,
                    ).await;
                    if matches!(result, Err(HubError::Unauthorized)) {
                        connection.close(MOBILE_UNAUTHORIZED.into(), b"");
                    }
                });
            }
            _ = sessions.join_next(), if !sessions.is_empty() => {}
        }
    }
}

/// Serves an established byte stream whose device ID was verified by the transport.
pub async fn serve_paired_stream(
    hub: &MobileHub,
    peer: String,
    devices: LinkStore,
    read: impl AsyncRead + Unpin,
    write: impl AsyncWrite + Unpin,
) -> Result<(), HubError> {
    let registry = devices.clone();
    let hub = hub.clone();
    let client = spawn_blocking(move || hub.connect_paired(&peer, &registry))
        .await
        .map_err(stream_error)??;
    serve_session(client, devices, read, write).await
}

async fn serve_session(
    client: Client,
    devices: LinkStore,
    read: impl AsyncRead + Unpin,
    mut write: impl AsyncWrite + Unpin,
) -> Result<(), HubError> {
    let read_commands = async {
        let mut reader = BufReader::new(read);
        while let Some(frame) = read_async_frame(&mut reader).await.map_err(stream_error)? {
            authorize(&devices, &client.device_id).await?;
            client.receive(frame.message)?;
        }
        Ok(())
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
    let authorized = spawn_blocking(move || devices.is_authorized(&peer))
        .await
        .map_err(stream_error)?
        .map_err(stream_error)?;
    if authorized { Ok(()) } else { Err(HubError::Unauthorized) }
}

fn stream_error(error: impl std::fmt::Display) -> HubError {
    HubError::Stream(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;
    use gsh_link::PairingTicket;
    use crate::decode_line;
    use std::io;
    use tokio::io::AsyncBufReadExt;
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
