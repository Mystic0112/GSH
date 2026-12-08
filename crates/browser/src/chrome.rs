use crate::{obscura::Obscura, BrowserError};
use std::{
    env,
    ffi::OsString,
    fs,
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const CANDIDATES: &[&str] = &[
    "google-chrome",
    "google-chrome-stable",
    "chromium",
    "chromium-browser",
    "chrome",
    "msedge",
    "microsoft-edge",
];

pub fn find_chrome() -> Result<PathBuf, BrowserError> {
    find_chrome_from(
        env::var_os("GSH_CHROME"),
        env::var_os("PATH"),
        cfg!(windows),
    )
}

fn find_chrome_from(
    override_path: Option<OsString>,
    path: Option<OsString>,
    windows: bool,
) -> Result<PathBuf, BrowserError> {
    if let Some(path) = override_path {
        let path = PathBuf::from(path);
        return if path.is_file() {
            Ok(path.canonicalize()?)
        } else {
            Err(BrowserError::Message(
                "GSH_CHROME não aponta para um arquivo existente".into(),
            ))
        };
    }
    if let Some(paths) = path {
        for dir in env::split_paths(&paths) {
            for name in CANDIDATES {
                let candidate = dir.join(if windows && !name.ends_with(".exe") {
                    format!("{name}.exe")
                } else {
                    (*name).to_owned()
                });
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }
    let defaults: &[&str] = if windows {
        &[
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        ]
    } else {
        &[
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/microsoft-edge",
            "/usr/bin/msedge",
        ]
    };
    if let Some(data) = dirs::data_dir() {
        let root = data.join("work.gorila.gshdesktop/chrome-for-testing");
        if let Ok(versions) = fs::read_dir(root) {
            let relative = if windows {
                "chrome-win64/chrome.exe"
            } else {
                "chrome-linux64/chrome"
            };
            let mut installed = versions
                .filter_map(Result::ok)
                .map(|entry| entry.path().join(relative))
                .filter(|candidate| candidate.is_file())
                .collect::<Vec<_>>();
            installed.sort();
            if let Some(path) = installed.pop() {
                return Ok(path);
            }
        }
    }
    defaults
        .iter()
        .map(PathBuf::from)
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| BrowserError::Message("Chrome, Chromium ou Edge não foi encontrado".into()))
}

pub fn install_chrome() -> Result<PathBuf, BrowserError> {
    let (platform, executable) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => ("linux64", "chrome-linux64/chrome"),
        ("windows", "x86_64") => ("win64", "chrome-win64/chrome.exe"),
        (os, arch) => {
            return Err(BrowserError::Message(format!(
                "Chrome for Testing install is unsupported on {os}/{arch}"
            )))
        }
    };
    let client = reqwest::blocking::Client::builder()
        .build()
        .map_err(|error| BrowserError::Message(error.to_string()))?;
    let versions: serde_json::Value = client
        .get("https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json")
        .send()
        .and_then(|response| response.error_for_status())
        .and_then(|response| response.json())
        .map_err(|error| BrowserError::Message(error.to_string()))?;
    let stable = &versions["channels"]["Stable"];
    let version = stable["version"]
        .as_str()
        .ok_or_else(|| BrowserError::Message("Chrome stable version is unavailable".into()))?;
    let url = stable["downloads"]["chrome"]
        .as_array()
        .and_then(|downloads| downloads.iter().find(|entry| entry["platform"] == platform))
        .and_then(|entry| entry["url"].as_str())
        .ok_or_else(|| BrowserError::Message("Chrome download is unavailable".into()))?;
    let expected = client
        .get(format!("{url}.sha256"))
        .send()
        .and_then(|response| response.error_for_status())
        .and_then(|response| response.text())
        .map_err(|error| BrowserError::Message(format!("Chrome SHA-256 unavailable: {error}")))?;
    let expected = expected
        .split_whitespace()
        .next()
        .ok_or_else(|| BrowserError::Message("Chrome SHA-256 is empty".into()))?;
    let mut bytes = Vec::new();
    client
        .get(url)
        .send()
        .and_then(|response| response.error_for_status())
        .map_err(|error| BrowserError::Message(error.to_string()))?
        .take(512 * 1024 * 1024)
        .read_to_end(&mut bytes)?;
    if !crate::verify_sha256(&bytes, expected) {
        return Err(BrowserError::Message(
            "Chrome checksum mismatch; refusing install".into(),
        ));
    }
    let root = dirs::data_dir()
        .ok_or_else(|| BrowserError::Message("cannot locate data directory".into()))?
        .join("work.gorila.gshdesktop/chrome-for-testing");
    fs::create_dir_all(&root)?;
    let temp = tempfile::Builder::new()
        .prefix("gsh-chrome-install-")
        .tempdir_in(&root)?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|error| BrowserError::Message(error.to_string()))?;
    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|error| BrowserError::Message(error.to_string()))?;
        let Some(path) = file.enclosed_name() else {
            return Err(BrowserError::Message("unsafe Chrome archive path".into()));
        };
        if file.is_dir() {
            continue;
        }
        if file.is_symlink() {
            return Err(BrowserError::Message(
                "Chrome archive symlinks are rejected".into(),
            ));
        }
        let mode = file.unix_mode().map(|mode| mode & 0o777).unwrap_or(0o644);
        let out = temp.path().join(path);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = fs::File::create(&out)?;
        std::io::copy(&mut file, &mut output)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&out, fs::Permissions::from_mode(mode))?;
        }
    }
    let source = temp.path().join(executable);
    if !source.is_file() {
        return Err(BrowserError::Message(
            "Chrome archive has no executable".into(),
        ));
    }
    let version_dir = root.join(version);
    if version_dir.exists() {
        fs::remove_dir_all(&version_dir)?;
    }
    fs::rename(temp.path(), &version_dir)?;
    let installed = version_dir.join(executable);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&installed, fs::Permissions::from_mode(0o755))?;
    }
    Ok(installed)
}

pub fn start_chrome() -> Result<Obscura, BrowserError> {
    let binary = find_chrome()?;
    let profile = tempfile::Builder::new().prefix("gsh-chrome-").tempdir()?;
    let active_port = profile.path().join("DevToolsActivePort");
    let mut profile_flag = OsString::from("--user-data-dir=");
    profile_flag.push(profile.path());
    let child = Command::new(binary)
        .args([
            "--headless=new",
            "--remote-debugging-port=0",
            "--remote-debugging-address=127.0.0.1",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-dev-shm-usage",
            "--disable-gpu",
            "--hide-scrollbars",
        ])
        .arg(profile_flag)
        .arg("about:blank")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let mut engine = Obscura::from_child(child, profile);
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if engine.child.try_wait()?.is_some() {
            return Err(BrowserError::Message(
                "Chrome encerrou antes de iniciar o CDP".into(),
            ));
        }
        if let Ok(file) = fs::File::open(&active_port) {
            let mut active = String::new();
            file.take(256).read_to_string(&mut active)?;
            if let Some((port, path)) = parse_active_port(&active) {
                engine.port = port;
                engine.browser_ws_path = Some(path.to_owned());
                return Ok(engine);
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(BrowserError::Message(
        "tempo esgotado aguardando Chrome CDP".into(),
    ))
}

fn parse_active_port(contents: &str) -> Option<(u16, &str)> {
    let mut lines = contents.lines();
    let port = lines
        .next()?
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0)?;
    let path = lines.next()?;
    let id = path.strip_prefix("/devtools/browser/")?;
    (!id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-'))
    .then_some((port, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_a_valid_local_devtools_endpoint() {
        assert_eq!(
            parse_active_port("9222\n/devtools/browser/1234-ab"),
            Some((9222, "/devtools/browser/1234-ab"))
        );
        assert_eq!(parse_active_port("9222\n"), None);
        assert_eq!(parse_active_port("0\n/devtools/browser/1234"), None);
        assert_eq!(parse_active_port("9222\n/devtools/browser/"), None);
    }

    #[test]
    #[ignore = "requires an installed Chrome"]
    fn chrome_navigates_with_the_existing_cdp_actions() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            BufReader::new(&mut stream)
                .read_line(&mut String::new())
                .unwrap();
            let page = "<!doctype html><h1>GSH browser fixture</h1>";
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                page.len()
            )
            .unwrap();
        });

        let chrome = start_chrome().unwrap();
        let profile = chrome.profile_path().unwrap().to_path_buf();
        let mut browser = crate::Browser::from_engine(chrome).unwrap();
        browser.goto(&url).unwrap();
        browser
            .wait("GSH browser fixture", Duration::from_secs(10))
            .unwrap();
        assert!(browser.snapshot().unwrap().contains("GSH browser fixture"));
        server.join().unwrap();
        drop(browser);
        assert!(!profile.exists(), "temporary Chrome profile still exists");
    }

    #[test]
    fn discovery_prefers_override_and_searches_path_candidates() {
        let temp = tempfile::tempdir().unwrap();
        let chrome = temp.path().join("google-chrome");
        fs::write(&chrome, b"browser").unwrap();
        assert_eq!(
            find_chrome_from(None, Some(temp.path().as_os_str().to_owned()), false).unwrap(),
            chrome
        );
        assert_eq!(
            find_chrome_from(Some(chrome.as_os_str().to_owned()), None, false).unwrap(),
            chrome.canonicalize().unwrap()
        );
        assert!(find_chrome_from(Some(OsString::from("missing")), None, false).is_err());
    }
}
