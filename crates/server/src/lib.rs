mod protocol;
mod pty;
mod server;
mod transport;

pub use transport::{
    connect_at, connect_local, connect_local_transport, default_endpoint_path, LocalConnection,
    LocalStream,
};

pub const PROTOCOL_VERSION: u32 = protocol::VERSION;

pub fn run_server(
    path: &std::path::Path,
    exit_on_idle: Option<std::time::Duration>,
    idle_keeps_sessions: bool,
) -> std::io::Result<()> {
    server::serve(path, exit_on_idle, idle_keeps_sessions)
}
