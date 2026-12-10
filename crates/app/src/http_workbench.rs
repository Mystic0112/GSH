//! Parser do dialeto REST Client e executor usado pela aba `.http` e pela CLI.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub name: String,
    pub method: String,
    pub url: String,
    pub headers: Vec<Header>,
    pub body: Option<String>,
    pub body_file: Option<String>,
    pub start_line: usize,
    pub end_line: usize,
}

impl Request {
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            format!("{} {}", self.method, self.url)
        } else {
            self.name.clone()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    pub variables: Vec<(String, String)>,
    pub requests: Vec<Request>,
}

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<Header>,
    pub body: String,
    pub size: usize,
    pub elapsed: Duration,
    pub truncated: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("no request found")]
    Empty,
    #[error("unresolved variable: {0}")]
    Variable(String),
    #[error("invalid URL: {0}")]
    Url(String),
    #[error("cannot read request body {path}: {source}")]
    Body {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("request failed: {0}")]
    Request(#[from] reqwest::Error),
}

impl Document {
    pub fn parse(input: &str) -> Self {
        let mut doc = Self::default();
        let mut current: Option<Request> = None;
        let mut pending_name = String::new();
        let mut in_body = false;
        let mut body_lines = Vec::new();
        let lines = gsh_core::strip_bom(input).lines().collect::<Vec<_>>();
        for (index, raw) in lines.iter().enumerate() {
            let line = *raw;
            let trimmed = line.trim();
            if trimmed.starts_with("###") {
                flush(&mut current, &mut body_lines, index, &mut doc.requests);
                current = Some(Request {
                    name: trimmed.trim_start_matches('#').trim().to_owned(),
                    method: String::new(),
                    url: String::new(),
                    headers: Vec::new(),
                    body: None,
                    body_file: None,
                    start_line: index,
                    end_line: lines.len(),
                });
                in_body = false;
                continue;
            }
            if current.as_ref().is_some_and(|_| in_body) {
                body_lines.push(line.to_owned());
                continue;
            }
            if let Some(name) = trimmed
                .strip_prefix("# @name ")
                .or_else(|| trimmed.strip_prefix("// @name "))
            {
                if let Some(request) = current.as_mut() {
                    request.name = name.trim().to_owned();
                } else {
                    pending_name = name.trim().to_owned();
                }
                continue;
            }
            if trimmed.starts_with('#') || trimmed.starts_with("//") {
                continue;
            }
            if let Some((key, value)) = trimmed.strip_prefix('@').and_then(|s| s.split_once('=')) {
                if current
                    .as_ref()
                    .is_none_or(|request| request.method.is_empty())
                {
                    doc.variables
                        .push((key.trim().to_owned(), value.trim().to_owned()));
                    continue;
                }
            }
            if let Some((method, url)) = parse_request_line(trimmed) {
                if current.as_ref().is_some_and(|r| !r.method.is_empty()) {
                    flush(&mut current, &mut body_lines, index, &mut doc.requests);
                }
                let request = current.get_or_insert_with(|| Request {
                    name: std::mem::take(&mut pending_name),
                    method: String::new(),
                    url: String::new(),
                    headers: Vec::new(),
                    body: None,
                    body_file: None,
                    start_line: index,
                    end_line: lines.len(),
                });
                request.method = method;
                request.url = url;
                request.start_line = index;
                continue;
            }
            let Some(request) = current.as_mut().filter(|r| !r.method.is_empty()) else {
                continue;
            };
            if trimmed.is_empty() {
                in_body = true;
                continue;
            }
            if let Some(path) = trimmed.strip_prefix("< ") {
                request.body_file = Some(path.trim().to_owned());
                continue;
            }
            if let Some((name, value)) = parse_header(trimmed) {
                request.headers.push(Header {
                    name: name.to_owned(),
                    value: value.to_owned(),
                });
                continue;
            }
            in_body = true;
            body_lines.push(line.to_owned());
        }
        flush(
            &mut current,
            &mut body_lines,
            lines.len(),
            &mut doc.requests,
        );
        doc
    }

    pub fn resolve(&self, input: &str) -> Result<String, HttpError> {
        let mut vars = std::collections::BTreeMap::new();
        for (key, value) in &self.variables {
            let resolved = expand(value, &vars)?;
            vars.insert(key.as_str(), resolved);
        }
        expand(input, &vars)
    }
}

fn flush(
    current: &mut Option<Request>,
    body: &mut Vec<String>,
    end: usize,
    requests: &mut Vec<Request>,
) {
    if let Some(mut request) = current.take() {
        if !request.method.is_empty() {
            while body.last().is_some_and(|line| line.trim().is_empty()) {
                body.pop();
            }
            request.body = (!body.is_empty()).then(|| body.join("\n"));
            request.end_line = end;
            requests.push(request);
        }
    }
    body.clear();
}

fn parse_request_line(line: &str) -> Option<(String, String)> {
    let mut words = line.split_whitespace();
    let method = words.next()?;
    let url = words.next()?;
    if words
        .next()
        .is_some_and(|version| !version.starts_with("HTTP/"))
        || words.next().is_some()
    {
        return None;
    }
    if !matches!(
        method.to_ascii_uppercase().as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS" | "TRACE"
    ) {
        return None;
    }
    Some((method.to_ascii_uppercase(), url.to_owned()))
}

fn parse_header(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once(':')?;
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    Some((name.trim(), value.trim()))
}

fn expand(
    input: &str,
    vars: &std::collections::BTreeMap<&str, String>,
) -> Result<String, HttpError> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        out.push_str(rest.get(..start).map_or("", |part| part));
        let after = rest.get(start + 2..).map_or("", |part| part);
        let end = after
            .find("}}")
            .ok_or_else(|| HttpError::Variable(after.to_owned()))?;
        let key = after.get(..end).map_or("", |part| part).trim();
        let value = vars
            .get(key)
            .ok_or_else(|| HttpError::Variable(key.to_owned()))?;
        out.push_str(value);
        rest = after.get(end + 2..).map_or("", |part| part);
    }
    out.push_str(rest);
    Ok(out)
}

pub async fn send(
    document: &Document,
    request: &Request,
    base_dir: &Path,
    timeout: Duration,
) -> Result<Response, HttpError> {
    if request.method.is_empty() {
        return Err(HttpError::Empty);
    }
    let url = document.resolve(&request.url)?;
    let parsed = reqwest::Url::parse(&url).map_err(|_| HttpError::Url(url.clone()))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(HttpError::Url(url));
    }
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()?
        .request(
            reqwest::Method::from_bytes(request.method.as_bytes())
                .map_err(|_| HttpError::Url(request.method.clone()))?,
            parsed,
        );
    for header in &request.headers {
        builder = builder.header(&header.name, document.resolve(&header.value)?);
    }
    if let Some(path) = &request.body_file {
        let path = resolve_path(base_dir, path);
        let body = std::fs::read(&path).map_err(|source| HttpError::Body { path, source })?;
        builder = builder.body(body);
    } else if let Some(body) = &request.body {
        builder = builder.body(document.resolve(body)?);
    }
    let started = Instant::now();
    let response = builder.send().await?;
    let status = response.status();
    let reason = status
        .canonical_reason()
        .map_or("", |reason| reason)
        .to_owned();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| Header {
            name: name.to_string(),
            value: value.to_str().map_or("", |value| value).to_owned(),
        })
        .collect();
    let mut response = response;
    let mut bytes = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = response.chunk().await? {
        let room = (8 * 1024 * 1024usize).saturating_sub(bytes.len());
        if chunk.len() > room {
            bytes.extend_from_slice(chunk.get(..room).map_or(&[] as &[u8], |part| part));
            truncated = true;
        } else {
            bytes.extend_from_slice(&chunk);
        }
        if room == 0 {
            truncated = true;
            break;
        }
    }
    let size = bytes.len();
    Ok(Response {
        status: status.as_u16(),
        reason,
        headers,
        body: String::from_utf8_lossy(&bytes).into_owned(),
        size,
        elapsed: started.elapsed(),
        truncated,
    })
}

fn resolve_path(base: &Path, path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_variables_multiple_requests_headers_and_body() {
        let doc = Document::parse("@host = https://example.test\n### List\nGET {{host}}/items\nAccept: application/json\n\n### Create\nPOST {{host}}/items\nContent-Type: application/json\n\n{\"x\": 1}");
        assert_eq!(doc.requests.len(), 2);
        assert_eq!(
            doc.requests
                .first()
                .and_then(|r| r.headers.first())
                .map(|h| h.name.as_str()),
            Some("Accept")
        );
        assert_eq!(
            doc.requests.get(1).and_then(|r| r.body.as_deref()),
            Some("{\"x\": 1}")
        );
        assert_eq!(
            doc.resolve("{{host}}/ok").ok().as_deref(),
            Some("https://example.test/ok")
        );
    }
    #[test]
    fn accepts_bom_before_the_first_request_line() {
        let source = "GET https://example.test/items\n";
        let expected = Document::parse(source);
        assert_eq!(expected.requests.len(), 1);
        assert_eq!(Document::parse(&format!("\u{feff}{source}")), expected);
    }
    #[test]
    fn unknown_template_variables_fail_before_sending() {
        assert!(Document::default().resolve("{{missing}}").is_err());
    }
    #[test]
    fn parses_name_pragma_and_external_body_path() {
        let document = Document::parse("# @name Create\nPOST https://example.test/items\nContent-Type: application/json\n< ./payload.json");
        assert_eq!(
            document
                .requests
                .first()
                .map(|request| request.name.as_str()),
            Some("Create")
        );
        assert_eq!(
            document
                .requests
                .first()
                .and_then(|request| request.body_file.as_deref()),
            Some("./payload.json")
        );
    }
}
