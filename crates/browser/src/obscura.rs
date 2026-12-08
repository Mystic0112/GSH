use crate::{BrowserError, Cdp};
use std::{
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
pub struct Obscura {
    pub child: Child,
    pub port: u16,
    pub token: String,
    pub(crate) browser_ws_path: Option<String>,
    profile: Option<tempfile::TempDir>,
}
impl Obscura {
    pub fn start() -> Result<Self, BrowserError> {
        start_obscura(false)
    }

    pub fn endpoint(&self) -> String {
        format!("http://127.0.0.1:{}/json/version", self.port)
    }

    pub fn websocket_endpoint(&self) -> String {
        format!(
            "ws://127.0.0.1:{}{}",
            self.port,
            self.browser_ws_path
                .as_deref()
                .unwrap_or("/devtools/browser")
        )
    }

    pub(crate) fn from_child(child: Child, profile: tempfile::TempDir) -> Self {
        Self {
            child,
            port: 0,
            token: String::new(),
            browser_ws_path: None,
            profile: Some(profile),
        }
    }

    pub(crate) fn uses_chrome(&self) -> bool {
        self.profile.is_some()
    }

    #[cfg(test)]
    pub(crate) fn profile_path(&self) -> Option<&std::path::Path> {
        self.profile.as_ref().map(tempfile::TempDir::path)
    }
}
impl Drop for Obscura {
    fn drop(&mut self) {
        if self.profile.is_some() && self.browser_ws_path.is_some() {
            // Chrome must stop its subprocesses before TempDir removes the profile.
            if let Ok(mut cdp) = Cdp::connect_local(
                &self.websocket_endpoint(),
                &self.token,
                Duration::from_millis(250),
            ) {
                let _ = cdp.call("Browser.close", serde_json::json!({}), None);
                let end = Instant::now() + Duration::from_secs(2);
                while Instant::now() < end {
                    if !matches!(self.child.try_wait(), Ok(None)) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
pub fn find_binary() -> Result<std::path::PathBuf, BrowserError> {
    let name = if cfg!(windows) {
        "obscura.exe"
    } else {
        "obscura"
    };
    if let Some(p) = std::env::var_os("GSH_OBSCURA") {
        let p = std::path::PathBuf::from(p);
        if p.is_file() {
            return Ok(p);
        }
        return Err(BrowserError::Message(
            "GSH_OBSCURA does not point to a file".into(),
        ));
    }
    // Sem diretório de dados ainda dá para achar o binário no PATH; a falha final instrui o install.
    if let Some(dir) = dirs::data_dir() {
        let p = dir.join("work.gorila.gshdesktop/obscura/0.2.7").join(name);
        if p.is_file() {
            return Ok(p);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&paths) {
            let p = d.join(name);
            if p.is_file() {
                return Ok(p);
            }
        }
    }
    Err(BrowserError::Message(
        "Obscura is not installed; run `gsh browser install`".into(),
    ))
}

pub fn start_engine(allow_private: bool) -> Result<Obscura, BrowserError> {
    match crate::start_chrome() {
        Ok(engine) => Ok(engine),
        Err(chrome_error) => match start_obscura(allow_private) {
            Ok(engine) => Ok(engine),
            Err(obscura_error) => Err(BrowserError::Message(format!(
                "No Chrome, Chromium, Edge, or Obscura engine is available. Install Chrome or run `gsh browser install --chrome`. Chrome: {chrome_error}; Obscura: {obscura_error}"
            ))),
        },
    }
}
pub fn start_obscura(allow_private: bool) -> Result<Obscura, BrowserError> {
    let bin = find_binary()?;
    let mut rng = [0u8; 32];
    getrandom::fill(&mut rng).map_err(|e| BrowserError::Message(e.to_string()))?;
    let token = rng.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let l = TcpListener::bind("127.0.0.1:0")?;
    let port = l.local_addr()?.port();
    drop(l);
    let ready =
        std::env::temp_dir().join(format!("gsh-obscura-{}-{port}.ready", std::process::id()));
    let mut cmd = Command::new(bin);
    cmd.args([
        "serve",
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
        "--ready-file",
    ])
    .arg(&ready)
    .arg("--quiet")
    .env("OBSCURA_CDP_TOKEN", &token)
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    if allow_private {
        cmd.env("OBSCURA_ALLOW_PRIVATE_NETWORK", "1");
    }
    let child = cmd.spawn()?;
    let mut o = Obscura {
        child,
        port,
        token,
        browser_ws_path: None,
        profile: None,
    };
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if o.child.try_wait()?.is_some() {
            return Err(BrowserError::Message(
                "Obscura exited before becoming ready".into(),
            ));
        }
        if ready.is_file() {
            let _ = std::fs::remove_file(ready);
            return Ok(o);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(BrowserError::Message(
        "timed out waiting for Obscura".into(),
    ))
}
