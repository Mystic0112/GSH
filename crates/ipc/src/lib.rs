//! Sockets do app: o servidor que recebe o status de turno do `gsh hook` (e, no
//! mesmo socket, os comandos da CLI `gsh`).
//!
//! Fica fora de `gsh-core` porque é I/O (socket, arquivo, threads); o core só
//! decodifica a linha ([`gsh_core::status`]). Só stdlib: uma thread aceita e
//! uma thread curta por conexão, entregando [`Delivery`] num
//! `std::sync::mpsc`. Sem async: o volume é um hook por chamada de ferramenta.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod server;
mod snapshot;

#[cfg(unix)]
pub use server::bind_private_unix;
pub use server::{
    gsh_dir_from_env, Delivery, Endpoint, PendingCommand, ServerConfig, ServerError, StatusServer,
    Transport,
};
pub use snapshot::{
    IslandSnapshot, SnapshotAgent, SnapshotAsk, SnapshotClient, SnapshotCommand, SnapshotFrame,
    SnapshotServer,
};

/// Compara tokens IPC sem encerrar a comparação no primeiro byte divergente.
pub fn token_matches(expected: &str, received: &str) -> bool {
    use std::iter;
    let mut diff = expected.len() ^ received.len();
    for (a, b) in expected
        .bytes()
        .chain(iter::repeat(0))
        .zip(received.bytes().chain(iter::repeat(0)))
        .take(expected.len().max(received.len()))
    {
        diff |= usize::from(a ^ b);
    }
    diff == 0
}

mod protocol {
    pub const VERSION: u32 = gsh_server::PROTOCOL_VERSION;
}

// Share the server's listener and connector without changing the terminal
// server or introducing another implementation of the Windows rendezvous.
#[allow(dead_code)]
#[path = "../../server/src/transport.rs"]
mod local_transport;

// The included module uses crate::protocol for its own hello wrapper.
pub mod whatsapp;
