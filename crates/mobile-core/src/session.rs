use std::{future::Future, io, time::Duration};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use gsh_link::{PairingTicket, MOBILE_ALPN, MOBILE_UNAUTHORIZED};
use gsh_mobile::{decode_line, encode_line, Command, MobileMessage};
use iroh::{
    endpoint::{presets, Connection, ConnectionError, ReadError, VarInt, WriteError},
    Endpoint,
};
use tokio::{
    io::{
        AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt,
        BufReader,
    },
    time::{interval_at, sleep, timeout, Instant, MissedTickBehavior},
};

use crate::{pairing::Device, state::Shared, ConnectionState, Failure};

const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const PING_INTERVAL: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(35);
const MAX_LINE_BYTES: usize = 2 * 1024 * 1024;
pub(crate) const INTERNAL_NONCE: &str = "gsh-mobile-core/health";

pub(crate) struct Pairing {
    pub(crate) ticket: PairingTicket,
    pub(crate) name: String,
}

#[derive(Default)]
pub(crate) struct Backoff {
    failures: u32,
}

impl Backoff {
    pub(crate) fn reset(&mut self) {
        self.failures = 0;
    }

    pub(crate) async fn wait<F: Future<Output = ()>>(&mut self, sleep: impl FnOnce(Duration) -> F) {
        let millis = (250_u64 << self.failures.min(7)).min(30_000);
        self.failures = self.failures.saturating_add(1);
        sleep(Duration::from_millis(millis)).await;
    }
}

pub(crate) async fn run(shared: &Shared, device: &Device, mut pairing: Option<Pairing>) {
    let mut backoff = Backoff::default();
    let mut endpoint = None;
    loop {
        let result = attempt(shared, device, &mut pairing, &mut endpoint, &mut backoff).await;
        let failure = result.err().unwrap_or(Failure::Network);
        match failure {
            Failure::Network => {
                shared.transition(ConnectionState::Reconnecting, Some(failure));
                backoff.wait(sleep).await;
            }
            Failure::Unauthorized => {
                shared.transition(ConnectionState::Unauthorized, Some(failure));
                break;
            }
            _ => {
                shared.transition(ConnectionState::Disconnected, Some(failure));
                break;
            }
        }
    }
}

async fn attempt(
    shared: &Shared,
    device: &Device,
    pairing: &mut Option<Pairing>,
    endpoint: &mut Option<Endpoint>,
    backoff: &mut Backoff,
) -> Result<(), Failure> {
    if let Some(request) = pairing.as_ref() {
        request
            .ticket
            .ensure_valid()
            .map_err(|_| Failure::ExpiredTicket)?;
    }
    let (connection, recv, send) = timeout(DIAL_TIMEOUT, async {
        if endpoint.is_none() {
            *endpoint = Some(
                Endpoint::builder(presets::N0)
                    .secret_key(device.key())
                    .bind()
                    .await
                    .map_err(|_| Failure::Network)?,
            );
        }
        let endpoint = endpoint.as_ref().ok_or(Failure::Network)?;
        let mut connection = dial(endpoint, device).await?;
        if let Some(request) = pairing.as_ref() {
            request
                .ticket
                .ensure_valid()
                .map_err(|_| Failure::ExpiredTicket)?;
            match pair_device(&connection, request).await {
                Ok(()) => *pairing = None,
                Err(Failure::Unauthorized) => {
                    // A lost ACK may leave this identity paired with an already-consumed ticket.
                    drop(connection);
                    *pairing = None;
                    connection = dial(endpoint, device).await?;
                }
                Err(failure) => return Err(failure),
            }
        }
        let (mut send, recv) = connection
            .open_bi()
            .await
            .map_err(|error| connection_failure(&error))?;
        send.write_all(b"MOBILE\n").await.map_err(write_failure)?;
        Ok::<_, Failure>((connection, recv, send))
    })
    .await
    .map_err(|_| Failure::Network)??;

    let mut result = run_stream(shared, recv, send, backoff).await;
    if matches!(result, Ok(()) | Err(Failure::Network))
        && connection
            .close_reason()
            .is_some_and(|reason| connection_failure(&reason) == Failure::Unauthorized)
    {
        result = Err(Failure::Unauthorized);
    }
    connection.close(0u32.into(), b"");
    result
}

async fn dial(endpoint: &Endpoint, device: &Device) -> Result<Connection, Failure> {
    endpoint
        .connect(device.address(), MOBILE_ALPN)
        .await
        .map_err(|_| Failure::Network)
}

async fn pair_device(connection: &Connection, request: &Pairing) -> Result<(), Failure> {
    let (mut send, mut recv) = connection.open_bi().await.map_err(|_| Failure::Network)?;
    let name = URL_SAFE_NO_PAD.encode(&request.name);
    let line = format!("PAIR {} {name}\n", request.ticket.secret);
    send.write_all(line.as_bytes())
        .await
        .map_err(write_failure)?;
    send.finish().map_err(|_| Failure::Network)?;
    let mut ack = [0; 3];
    AsyncReadExt::read_exact(&mut recv, &mut ack)
        .await
        .map_err(|error| read_failure(&error))?;
    if ack != *b"OK\n" {
        return Err(Failure::Protocol);
    }
    Ok(())
}

pub(crate) async fn run_stream(
    shared: &Shared,
    read: impl AsyncRead + Unpin,
    mut write: impl AsyncWrite + Unpin,
    backoff: &mut Backoff,
) -> Result<(), Failure> {
    let mut read = BufReader::new(read);
    write_ping(&mut write).await?;
    // The server only echoes this nonce after checking the device against its registry.
    timeout(DIAL_TIMEOUT, async {
        loop {
            let event = read_event(&mut read).await?;
            if is_health_reply(&event) {
                return Ok::<_, Failure>(());
            }
            shared.apply(event.into());
        }
    })
    .await
    .map_err(|_| Failure::Network)??;
    backoff.reset();
    let (mut commands, restore) = shared.connected();

    let incoming = async {
        loop {
            let event = timeout(READ_TIMEOUT, read_event(&mut read))
                .await
                .map_err(|_| Failure::Network)??;
            if !is_health_reply(&event) {
                shared.apply(event.into());
            }
        }
    };
    let outgoing = async {
        for command in restore {
            write_command(&mut write, command).await?;
        }
        let mut pings = interval_at(Instant::now() + PING_INTERVAL, PING_INTERVAL);
        pings.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                next = commands.recv() => {
                    let Some(command) = next else { return Ok(()) };
                    write_command(&mut write, command).await?;
                }
                _ = pings.tick() => write_ping(&mut write).await?,
            }
        }
    };
    tokio::select! {
        result = incoming => result,
        result = outgoing => result,
    }
}

fn is_health_reply(event: &gsh_mobile::Event) -> bool {
    matches!(event, gsh_mobile::Event::Pong { nonce } if nonce == INTERNAL_NONCE)
}

async fn read_event(
    reader: &mut (impl AsyncBufRead + Unpin),
) -> Result<gsh_mobile::Event, Failure> {
    let mut line = String::new();
    let read = reader
        .take((MAX_LINE_BYTES + 1) as u64)
        .read_line(&mut line)
        .await
        .map_err(|error| {
            if error.kind() == io::ErrorKind::InvalidData {
                Failure::Protocol
            } else {
                read_failure(&error)
            }
        })?;
    if read == 0 {
        return Err(Failure::Network);
    }
    if read > MAX_LINE_BYTES || !line.ends_with('\n') {
        return Err(Failure::Protocol);
    }
    match decode_line(&line).map_err(|_| Failure::Protocol)?.message {
        MobileMessage::Event(event) => Ok(event),
        MobileMessage::Command(_) => Err(Failure::Protocol),
    }
}

async fn write_ping(writer: &mut (impl AsyncWrite + Unpin)) -> Result<(), Failure> {
    write_command(
        writer,
        Command::Ping {
            nonce: INTERNAL_NONCE.into(),
        },
    )
    .await
}

async fn write_command(
    writer: &mut (impl AsyncWrite + Unpin),
    command: Command,
) -> Result<(), Failure> {
    let line = encode_line(MobileMessage::Command(command)).map_err(|_| Failure::Protocol)?;
    timeout(WRITE_TIMEOUT, writer.write_all(line.as_bytes()))
        .await
        .map_err(|_| Failure::Network)?
        .map_err(|error| read_failure(&error))
}

fn read_failure(error: &io::Error) -> Failure {
    let Some(cause) = error.get_ref() else {
        return Failure::Network;
    };
    let unauthorized = VarInt::from(MOBILE_UNAUTHORIZED);
    match (
        cause.downcast_ref::<ReadError>(),
        cause.downcast_ref::<WriteError>(),
    ) {
        (Some(ReadError::Reset(code)), _) | (_, Some(WriteError::Stopped(code)))
            if *code == unauthorized =>
        {
            Failure::Unauthorized
        }
        (Some(ReadError::ConnectionLost(error)), _)
        | (_, Some(WriteError::ConnectionLost(error))) => connection_failure(error),
        _ => Failure::Network,
    }
}

fn connection_failure(error: &ConnectionError) -> Failure {
    if matches!(error, ConnectionError::ApplicationClosed(reason)
        if reason.error_code == VarInt::from(MOBILE_UNAUTHORIZED))
    {
        Failure::Unauthorized
    } else {
        Failure::Network
    }
}

fn write_failure(error: WriteError) -> Failure {
    read_failure(&error.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::endpoint::ApplicationClose;

    #[test]
    fn revoked_quic_connection_is_not_treated_as_a_network_failure() {
        let close = ConnectionError::ApplicationClosed(ApplicationClose {
            error_code: MOBILE_UNAUTHORIZED.into(),
            reason: Default::default(),
        });
        assert_eq!(
            read_failure(&ReadError::ConnectionLost(close.clone()).into()),
            Failure::Unauthorized
        );
        assert_eq!(
            write_failure(WriteError::ConnectionLost(close)),
            Failure::Unauthorized
        );
        assert_eq!(
            read_failure(&io::ErrorKind::UnexpectedEof.into()),
            Failure::Network
        );
    }

    #[tokio::test]
    async fn overlong_line_fails_before_json_decoding() {
        let bytes = vec![b' '; MAX_LINE_BYTES + 1];
        let mut reader = BufReader::new(bytes.as_slice());
        assert_eq!(read_event(&mut reader).await, Err(Failure::Protocol));
    }
}
