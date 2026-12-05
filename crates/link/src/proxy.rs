use std::io;

use iroh::endpoint::{RecvStream, SendStream};
use tokio::{
    io::{copy, split, AsyncRead, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
};

pub async fn bridge(socket: TcpStream, send: SendStream, recv: RecvStream) -> io::Result<()> {
    bridge_stream(socket, send, recv).await
}

#[cfg(target_os = "linux")]
pub async fn bridge_to_server(send: SendStream, recv: RecvStream) -> io::Result<()> {
    let home = std::env::var_os("HOME").ok_or_else(|| io::Error::other("HOME is unset"))?;
    let path = std::path::PathBuf::from(home)
        .join(".gsh")
        .join("run")
        .join("gsh-server.sock");
    let socket = tokio::net::UnixStream::connect(path).await?;
    bridge_stream(socket, send, recv).await
}

#[cfg(not(target_os = "linux"))]
pub async fn bridge_to_server(_send: SendStream, _recv: RecvStream) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the GSH terminal server currently exposes a Unix socket",
    ))
}

async fn bridge_stream<S>(socket: S, send: SendStream, recv: RecvStream) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut socket_read, mut socket_write) = split(socket);
    let upload = async {
        let mut send = send;
        copy(&mut socket_read, &mut send).await?;
        send.finish()
            .map_err(|error| io::Error::other(error.to_string()))
    };
    let download = async {
        let mut recv = recv;
        copy(&mut recv, &mut socket_write).await?;
        socket_write.shutdown().await
    };
    tokio::try_join!(upload, download)?;
    Ok(())
}
