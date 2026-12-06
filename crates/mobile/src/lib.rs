#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

//! Protocolo independente de transporte para clientes móveis GSH.

#[cfg(feature = "server")]
mod hub;
mod protocol;
#[cfg(feature = "server")]
mod transport;

#[cfg(feature = "server")]
pub use hub::{
    Client, ClientCommand, FramePacer, FrameSubscription, HubError, MobileHub, Subscriber,
};
pub use protocol::{
    decode_line, encode_line, is_valid_command, read_async_frame, read_frame, write_message, Agent, AgentState, BrowserFrame, Command,
    Event, Frame, MobileMessage, PermissionDecision, PermissionRequest, PlanDecision, PlanRequest,
    ProtocolError, QuestionRequest, Workspace, MAX_LINE_BYTES, PROTOCOL_VERSION,
};
#[cfg(feature = "server")]
pub use transport::{serve_iroh, serve_paired_stream, MobileEndpoint};
