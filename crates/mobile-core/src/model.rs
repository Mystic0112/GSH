use std::collections::HashMap;

use gsh_mobile as wire;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Enum)]
pub enum ConnectionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
    Unauthorized,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum Failure {
    Network,
    Protocol,
    Unauthorized,
    ExpiredTicket,
    SecureStorage,
    NotPaired,
    AlreadyPairedToAnotherHost,
}

#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct StateSnapshot {
    pub connection: ConnectionState,
    pub last_failure: Option<Failure>,
    pub workspaces: Vec<Workspace>,
    pub pending_requests: HashMap<String, PendingRequest>,
    pub latest_messages: HashMap<String, Vec<AgentMessage>>,
    pub frames: HashMap<String, BrowserFrame>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub agents: Vec<Agent>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub state: AgentState,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Enum)]
pub enum AgentState {
    Working,
    NeedsYou,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum PendingRequest {
    Permission {
        request_id: String,
        agent_id: String,
        tool: String,
        input_json: String,
        description: Option<String>,
        always_rule: Option<String>,
        options: Vec<String>,
    },
    Question {
        request_id: String,
        agent_id: String,
        prompt: String,
        details_json: String,
        options: Vec<String>,
    },
    Plan {
        request_id: String,
        agent_id: String,
        plan: String,
        details_json: String,
        options: Vec<String>,
    },
}

impl PendingRequest {
    pub(crate) fn request_id(&self) -> &str {
        match self {
            Self::Permission { request_id, .. }
            | Self::Question { request_id, .. }
            | Self::Plan { request_id, .. } => request_id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct AgentMessage {
    pub agent_id: String,
    pub role: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct BrowserFrame {
    pub agent_id: String,
    pub sequence: u64,
    pub mime: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum Event {
    Snapshot { workspaces: Vec<Workspace> },
    Request { request: PendingRequest },
    RequestCleared { request_id: String },
    TurnFinished { agent_id: String, result: String },
    AgentMessage { message: AgentMessage },
    BrowserFrame { frame: BrowserFrame },
    Pong { nonce: String },
    Failed { reason: Failure },
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum MessageTarget {
    Chat,
    Terminal,
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum PlanDecision {
    Approve,
    Adjust { text: String },
}

impl From<PlanDecision> for wire::PlanDecision {
    fn from(value: PlanDecision) -> Self {
        match value {
            PlanDecision::Approve => Self::Approve,
            PlanDecision::Adjust { text } => Self::Adjust { text },
        }
    }
}

impl From<wire::Event> for Event {
    fn from(event: wire::Event) -> Self {
        match event {
            wire::Event::Snapshot { workspaces } => Self::Snapshot {
                workspaces: workspaces
                    .into_iter()
                    .map(|workspace| Workspace {
                        id: workspace.id,
                        name: workspace.name,
                        agents: workspace
                            .agents
                            .into_iter()
                            .map(|agent| Agent {
                                id: agent.id,
                                name: agent.name,
                                state: match agent.state {
                                    wire::AgentState::Working => AgentState::Working,
                                    wire::AgentState::NeedsYou => AgentState::NeedsYou,
                                    wire::AgentState::Stopped => AgentState::Stopped,
                                },
                            })
                            .collect(),
                    })
                    .collect(),
            },
            wire::Event::Permission { request } => Self::Request {
                request: PendingRequest::Permission {
                    request_id: request.request_id,
                    agent_id: request.agent_id,
                    tool: request.tool,
                    input_json: request.input.to_string(),
                    description: request.description,
                    always_rule: request.always_rule,
                    options: request.options,
                },
            },
            wire::Event::Question { request } => Self::Request {
                request: PendingRequest::Question {
                    request_id: request.request_id,
                    agent_id: request.agent_id,
                    prompt: request.prompt,
                    details_json: request.details.to_string(),
                    options: request.options,
                },
            },
            wire::Event::Plan { request } => Self::Request {
                request: PendingRequest::Plan {
                    request_id: request.request_id,
                    agent_id: request.agent_id,
                    plan: request.plan,
                    details_json: request.details.to_string(),
                    options: request.options,
                },
            },
            wire::Event::RequestCleared { request_id } => Self::RequestCleared { request_id },
            wire::Event::TurnFinished { agent_id, result } => {
                Self::TurnFinished { agent_id, result }
            }
            wire::Event::AgentMessage {
                agent_id,
                role,
                text,
            } => Self::AgentMessage {
                message: AgentMessage {
                    agent_id,
                    role,
                    text,
                },
            },
            wire::Event::BrowserFrame { frame } => Self::BrowserFrame {
                frame: BrowserFrame {
                    agent_id: frame.agent_id,
                    sequence: frame.sequence,
                    mime: frame.mime,
                    bytes: frame.bytes,
                    width: frame.width,
                    height: frame.height,
                },
            },
            wire::Event::Pong { nonce } => Self::Pong { nonce },
        }
    }
}
