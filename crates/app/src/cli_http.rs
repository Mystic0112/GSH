use std::path::Path;
use std::sync::mpsc::SyncSender;
use std::time::Duration;

use iced::Task;
use serde_json::{json, Map, Value};

use crate::{
    http_workbench::{self, Document, HttpError, Request, Response},
    labels, Msg,
};

fn request_at<'a>(document: &'a Document, selector: &str) -> Option<&'a Request> {
    if selector.is_empty() {
        document.requests.first()
    } else if let Ok(index) = selector.parse::<i64>() {
        usize::try_from(index)
            .ok()
            .and_then(|index| document.requests.get(index))
    } else {
        document
            .requests
            .iter()
            .find(|request| request.label().eq_ignore_ascii_case(selector))
    }
}

fn response_json(request: &Request, response: Response) -> Value {
    let headers: Map<String, Value> = response
        .headers
        .into_iter()
        .map(|header| (header.name, Value::String(header.value)))
        .collect();
    let mut value = json!({
        "status": response.status, "reason": response.reason, "headers": headers,
        "sizeBytes": response.size, "elapsedMs": response.elapsed.as_millis(),
        "truncated": response.truncated, "request": request.label(),
    });
    if let Some(fields) = value.as_object_mut() {
        match serde_json::from_str(&response.body) {
            Ok(body) => fields.insert("json".into(), body),
            Err(_) => fields.insert("body".into(), Value::String(response.body)),
        };
    }
    value
}

fn error_json(error: HttpError) -> Value {
    let kind = match &error {
        HttpError::Empty => "no_request",
        HttpError::Url(_) => "invalid_url",
        HttpError::Variable(_) => "unresolved_variable",
        HttpError::Body { .. } => "body_file_unreadable",
        HttpError::Request(source) if source.is_timeout() => "timeout",
        HttpError::Request(_) => "connection_failed",
    };
    failure(kind, &error.to_string())
}

fn failure(kind: &str, message: &str) -> Value {
    json!({"ok":false,"error":{"kind":kind,"message":message}})
}

pub(crate) fn handle(cmd: &str, root: &Path, args: &Value, reply: SyncSender<Value>) -> Task<Msg> {
    let Some(path) = args
        .get("path")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())
    else {
        let _ = reply.send(failure("error", labels::CLI_HTTP_MISSING_PATH));
        return Task::none();
    };
    let path = root.join(path);
    let source = match std::fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) => {
            let _ = reply.send(failure(
                "error",
                &labels::cli_http_read_error(&path, &error),
            ));
            return Task::none();
        }
    };
    let document = Document::parse(&source);
    if cmd == "http-list" {
        let requests: Vec<_> = document.requests.iter().enumerate().map(|(index, request)| {
            json!({"index": index, "name": request.label(), "method": request.method, "url": request.url})
        }).collect();
        let _ = reply.send(json!({"ok":true,"data":requests}));
        return Task::none();
    }

    let selector = args
        .get("request")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Some(request) = request_at(&document, selector).cloned() else {
        let _ = reply.send(failure("no_request", labels::CLI_HTTP_NO_REQUEST));
        return Task::none();
    };
    let timeout = args
        .get("timeout")
        .and_then(Value::as_u64)
        .unwrap_or(30)
        .clamp(1, 55);
    let base = path.parent().unwrap_or(root).to_path_buf();
    Task::perform(
        async move {
            match http_workbench::send(&document, &request, &base, Duration::from_secs(timeout))
                .await
            {
                Ok(response) => json!({"ok":true,"data":response_json(&request, response)}),
                Err(error) => error_json(error),
            }
        },
        move |response| {
            let _ = reply.send(response);
            Msg::Noop
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_request_by_index_or_name() {
        let doc = Document::parse(
            "### First\nGET https://example.test\n\n### Second\nGET https://example.test/2",
        );
        assert_eq!(request_at(&doc, "").unwrap().label(), "First");
        assert_eq!(request_at(&doc, "1").unwrap().label(), "Second");
        assert_eq!(request_at(&doc, "second").unwrap().label(), "Second");
        assert!(request_at(&doc, "-1").is_none());
        assert!(request_at(&doc, "2").is_none());
    }
}
