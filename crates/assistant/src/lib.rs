//! Assistente de voz do GSH, sem UI.
//!
//! - [`intent`]: o que a pessoa pediu (puro).
//! - [`apps`]: aplicativos que podem ser abertos e quais pedem aprovação.
//! - [`wake`]: detector local "hey jarvis" (openWakeWord).
//! - [`mic`]: microfone em 16 kHz mono. O áudio nunca vai para o disco.
//! - [`speech`]: fala do sistema (Windows): ouvir uma frase e falar.
//! - [`screen`]: captura da janela em primeiro plano, só quando a pessoa pede.
//! - [`runtime`]: a thread que junta tudo e conversa com a UI por canais.
//!
//! Quem decide uma ação é sempre a frase da pessoa, por regra em código. O modelo de
//! linguagem só devolve texto para ser falado: roda sem ferramentas e sem conectores.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod apps;
pub mod brain;
pub mod error;
pub mod intent;
pub mod mic;
pub mod runtime;
pub mod screen;
pub mod speech;
pub mod wake;

pub use error::AssistantError;
pub use runtime::{start, Command, Event, Handle, Options, State};
