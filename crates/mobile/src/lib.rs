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

pub use hub::{Client, FramePacer, HubError, MobileHub, Subscriber};
pub use protocol::{decode_line, encode_line, read_frame, write_message, Agent, AgentState, BrowserFrame, Command, Event, Frame, MobileMessage, PermissionDecision, PermissionRequest, PlanDecision, PlanRequest, ProtocolError, QuestionRequest, Workspace, PROTOCOL_VERSION};
