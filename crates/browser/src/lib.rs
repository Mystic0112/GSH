mod actions;
mod cdp;
mod chrome;
mod daemon;
mod frames;
mod input;
mod install;
mod obscura;
mod snapshot;
mod url;

pub use actions::Browser;
pub use actions::{run_action, Action, BrowserState};
pub use cdp::{BrowserError, Cdp, ScreencastFrame};
pub use chrome::{find_chrome, install_chrome, start_chrome};
pub use daemon::{client_command, daemon_main, Endpoint};
pub use frames::{stream_frames, stream_frames_to};
pub use input::{insert_text, key, map_point, mouse, resize, wheel, PagePoint};
pub use install::{asset_name, install, verify_sha256};
pub use obscura::{find_binary, start_obscura, Obscura};
pub use snapshot::{snapshot, truncate, Snapshot};
pub use url::validate_url;

pub fn cli(args: &[String]) -> Result<String, BrowserError> {
    if args.first().map(String::as_str) == Some("install") {
        let chrome = args.iter().any(|arg| arg == "--chrome");
        if chrome {
            install_chrome()?;
        } else {
            install()?;
        }
        let installed = if chrome {
            "Chrome for Testing installed."
        } else {
            "Obscura installed."
        };
        return Ok(if args.iter().any(|arg| arg == "--json") {
            serde_json::json!({"ok":true,"result":installed}).to_string()
        } else {
            installed.into()
        });
    }
    client_command(args)
}
