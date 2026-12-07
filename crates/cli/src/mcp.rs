//! Servidor MCP stdio dos apps desktop, usando o mesmo socket de comandos do `gsh`.

use std::io::{BufRead, Write};
use std::time::Duration;

use gsh_core::wire::cmd_request;
use serde_json::{json, Value};

use crate::{error::CliError, transport};

const TIMEOUT: Duration = Duration::from_secs(60);

pub fn run(agent: Option<&str>) -> Result<Option<String>, CliError> {
    let hint = crate::env::self_tab_id();
    let tab = request(
        "mcp-whoami",
        hint.as_deref(),
        json!({"pids":process_ancestry(std::process::id())}),
    )
    .ok()
    .and_then(|data| data.get("tabId").and_then(Value::as_str).map(str::to_owned))
    .or_else(|| agent.map(|agent| format!("ext:{agent}")))
    .ok_or_else(|| {
        CliError::App("gsh mcp: no terminal tab found; pass --agent for a desktop app".into())
    })?;

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| CliError::App(format!("MCP stdin: {error}")))?;
        let request: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(error) => {
                let response = json!({"jsonrpc":"2.0", "id":null, "error":{"code":-32700,"message":error.to_string()}});
                writeln!(output, "{response}")
                    .map_err(|error| CliError::App(format!("MCP stdout: {error}")))?;
                output
                    .flush()
                    .map_err(|error| CliError::App(format!("MCP stdout: {error}")))?;
                continue;
            }
        };
        if let Some(response) = handle(&request, &tab) {
            writeln!(output, "{response}")
                .map_err(|error| CliError::App(format!("MCP stdout: {error}")))?;
            output
                .flush()
                .map_err(|error| CliError::App(format!("MCP stdout: {error}")))?;
        }
    }
    Ok(None)
}

#[cfg(target_os = "linux")]
fn process_ancestry(pid: u32) -> Vec<u32> {
    let mut pids = vec![pid];
    for _ in 0..63 {
        let Some(pid) = pids.last() else { break };
        let Some(parent) = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .as_deref()
            .and_then(linux_parent_pid)
        else {
            break;
        };
        if parent == 0 || pids.contains(&parent) {
            break;
        }
        pids.push(parent);
    }
    pids
}

#[cfg(not(target_os = "linux"))]
fn process_ancestry(pid: u32) -> Vec<u32> {
    vec![pid]
}

#[cfg(target_os = "linux")]
fn linux_parent_pid(stat: &str) -> Option<u32> {
    let (_, fields) = stat.rsplit_once(')')?;
    fields.split_whitespace().nth(1)?.parse().ok()
}

fn handle(request: &Value, tab: &str) -> Option<Value> {
    let id = request.get("id")?.clone();
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let result = match method {
        "initialize" => {
            json!({"protocolVersion":"2024-11-05", "capabilities":{"tools":{}}, "serverInfo":{"name":"gsh","version":gsh_core::VERSION}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let name = request
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let args = request
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(tab, name, args) {
                Ok(value) => {
                    json!({"content":[{"type":"text","text":value.to_string()}], "isError":false})
                }
                Err(error) => json!({"content":[{"type":"text","text":error}], "isError":true}),
            }
        }
        "notifications/initialized" | "notifications/cancelled" => return None,
        _ => {
            return Some(
                json!({"jsonrpc":"2.0", "id":id, "error":{"code":-32601,"message":format!("method not found: {method}")}}),
            )
        }
    };
    Some(json!({"jsonrpc":"2.0", "id":id, "result":result}))
}

fn tools() -> Vec<Value> {
    vec![
        json!({"name":"send", "description":"Send a message to an agent in this GSH workspace.", "inputSchema":{"type":"object","properties":{"to":{"type":"string"},"text":{"type":"string"}},"required":["to","text"]}}),
        json!({"name":"deliver", "description":"Deliver a file to a teammate's agent.", "inputSchema":{"type":"object","properties":{"to":{"type":"string"},"path":{"type":"string"},"note":{"type":"string"}},"required":["to","path"]}}),
        json!({"name":"peers", "description":"List agents connected to this agent in the graph.", "inputSchema":{"type":"object","properties":{}}}),
        json!({"name":"list_agents", "description":"List agents in this GSH workspace.", "inputSchema":{"type":"object","properties":{}}}),
        json!({"name":"wait_messages", "description":"Get messages waiting for this agent.", "inputSchema":{"type":"object","properties":{"timeout_seconds":{"type":"integer","minimum":0,"maximum":55}}}}),
    ]
}

fn call_tool(tab: &str, name: &str, args: Value) -> Result<Value, String> {
    let (command, args) = match name {
        "send" => (
            "msg",
            json!({"to":args.get("to").and_then(Value::as_str).unwrap_or_default(), "text":args.get("text").and_then(Value::as_str).unwrap_or_default()}),
        ),
        "deliver" => {
            let path = args
                .get("path")
                .and_then(Value::as_str)
                .filter(|path| !path.is_empty())
                .ok_or("missing file path")?;
            (
                "deliver",
                json!({
                    "to": args.get("to"), "path": crate::env::resolve_path(path),
                    "text": args.get("note")
                }),
            )
        }
        "peers" => ("peers", Value::Null),
        "list_agents" => ("agents", Value::Null),
        "wait_messages" => (
            "ext-wait",
            json!({"timeout":args.get("timeout_seconds").or_else(|| args.get("timeout")).and_then(Value::as_u64).unwrap_or(45).min(55)}),
        ),
        _ => return Err(format!("unknown tool: {name}")),
    };
    if tab.starts_with("ext:") {
        request("ext-ping", Some(tab), Value::Null)?;
    }
    request(command, Some(tab), args)
}

fn request(command: &str, tab: Option<&str>, args: Value) -> Result<Value, String> {
    let timeout = if matches!(command, "ext-ping" | "mcp-whoami") {
        Duration::from_secs(3)
    } else {
        TIMEOUT
    };
    let response = transport::request(cmd_request(command, tab, Some(args)), timeout)
        .map_err(|error| error.to_string())?;
    if response.is_ok() {
        Ok(response.data())
    } else {
        Err(response.error_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn parses_proc_stat_even_when_the_command_contains_parentheses() {
        assert_eq!(
            linux_parent_pid("98 (a tricky ) process) S 12 98"),
            Some(12)
        );
        assert_eq!(linux_parent_pid("98 (partial)"), None);
    }

    #[test]
    fn initialize_and_tool_catalog_are_valid_mcp_responses() {
        let init = handle(
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
            "cursor",
        )
        .expect("response");
        assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
        let list = handle(
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            "cursor",
        )
        .expect("response");
        assert_eq!(list["result"]["tools"].as_array().map(Vec::len), Some(5));
        assert!(handle(
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            "cursor"
        )
        .is_none());
    }
}
