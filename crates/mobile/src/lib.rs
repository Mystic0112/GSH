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

mod hub;
mod protocol;
mod transport;

pub use hub::{
    Client, ClientCommand, FramePacer, FrameSubscription, HubError, MobileHub, Subscriber,
};
pub use protocol::{
    decode_line, encode_line, read_frame, write_message, Agent, AgentState, BrowserFrame, Command,
    Event, Frame, MobileMessage, PermissionDecision, PermissionRequest, PlanDecision, PlanRequest,
    ProtocolError, QuestionRequest, Workspace, PROTOCOL_VERSION,
};
pub use transport::{serve_iroh, MobileEndpoint};
