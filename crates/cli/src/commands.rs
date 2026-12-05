//! Execução dos verbos: monta a requisição com `gsh-core`, fala com o app pelo
//! [`transport`] e formata a saída. Cada verbo devolve o texto do stdout (já
//! com a quebra de linha final); erro e código de saída vêm de [`CliError`].

use std::io::{Read, Write};
use std::time::Duration;

use gsh_core::tabs::format_tab_list;
use gsh_core::wire::{cmd_request, Response};
use serde_json::{json, Map, Value};

use crate::args::{Command, Target};
use crate::env::{resolve_path, self_tab_id};
use crate::error::CliError;
use crate::{hook, transport};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// Executa o comando. `Ok(None)` = nada no stdout.
pub fn run(cmd: Command) -> Result<Option<String>, CliError> {
    match cmd {
        Command::Help(text) => Ok(Some(with_newline(text))),
        Command::Version => Ok(Some(format!("gsh {}\n", gsh_core::VERSION))),
        Command::Hook { harness } => hook::run(&harness),
        Command::Mcp { agent } => crate::mcp::run(agent.as_deref()),
        Command::Mobile { serve } => mobile(serve).map(Some),
        Command::Msg { to, text, json } => msg(&to, &text, json).map(Some),
        Command::TeamSend { to, text, json } => team_send(&to, &text, json).map(Some),
        Command::Send {
            text,
            enter,
            target,
        } => send_to_tab(&text, enter, &target),
        Command::SendKey { keys, target } => send_keys_to_tab(&keys, &target),
        Command::TeamPeers { json } => team_peers(json),
        Command::Deliver {
            to,
            file,
            note,
            json,
        } => deliver(&to, &file, &note, json).map(Some),
        Command::Open { path, target } => {
            call(cmd_request(
                "open",
                target.resolve(self_tab_id()).as_deref(),
                Some(json!({"path": resolve_path(&path)})),
            ))?;
            Ok(None)
        }
        Command::ReadTab {
            label,
            lines,
            offset,
            from_start,
            target,
            json,
        } => read_tab(label, lines, offset, from_start, &target, json),
        Command::RenameTab {
            label,
            title,
            target,
            json,
        } => rename_tab(label, &title, &target, json).map(Some),
        Command::Interrupt {
            label,
            force,
            target,
            json,
        } => interrupt_tab(label, force, &target, json).map(Some),
        Command::WaitIdle {
            label,
            target,
            json,
        } => wait_idle(label, &target, json).map(Some),
        Command::NewTab {
            cwd,
            title,
            split,
            target,
            json,
        } => new_tab(cwd, title, split.map(|s| s.wire()), &target, json).map(Some),
        Command::CloseTab {
            label,
            target,
            json,
        } => close_tab(label, &target, json).map(Some),
        Command::ListTabs { target, json } => list_tabs(&target, json),
        Command::ListWorkspaces { json } => list_workspaces(json),
        Command::NewWorkspace {
            path,
            host,
            name,
            tab_id,
            json,
        } => new_workspace(
            &path,
            host.as_deref(),
            name.as_deref(),
            tab_id.as_deref(),
            json,
        )
        .map(Some),
        Command::CloseWorkspace {
            target,
            tab_id,
            json,
        } => close_workspace(target.as_deref(), tab_id.as_deref(), json).map(Some),
        Command::RenameWorkspace {
            target,
            name,
            tab_id,
            json,
        } => rename_workspace(target.as_deref(), &name, tab_id.as_deref(), json).map(Some),
        Command::Exec {
            command,
            cwd,
            timeout,
            tab_id,
            json,
        } => run_exec(&command, cwd.as_deref(), timeout, tab_id.as_deref(), json).map(|_| None),
        Command::Database { wire, args, tab_id } => database_command(wire, args, tab_id),
        Command::TasksHttp { wire, args } => workbench_command(wire, args),

        Command::Ipc {
            wire,
            args,
            tab_id,
            json,
        } => ipc_command(wire, args, tab_id, json),
        Command::InstallSkill(args) => crate::skills::install(&args).map(Some),
        Command::PanelNew { template, path } => panel_new(&template, &path),
        Command::Telemetry(_) => Ok(None),
        Command::LocalSend { args } => crate::localsend::run(&args),
    }
}

fn workbench_command(wire: &str, args: Value) -> Result<Option<String>, CliError> {
    let mut args = args;
    if let Some(path) = args.get("path").and_then(Value::as_str).map(resolve_path) {
        if let Some(object) = args.as_object_mut() {
            object.insert("path".into(), Value::String(path));
        }
    }
    let mut tab_id = None;
    if let Some(object) = args.as_object_mut() {
        tab_id = object
            .remove("tab-id")
            .and_then(|value| value.as_str().map(str::to_owned));
        if let Some(workspace) = object.get("workspace").and_then(Value::as_str) {
            if let Some(workspace) = workspace_target(Some(workspace)) {
                object.insert("workspace".into(), Value::String(workspace));
            }
        }
    }
    let response = transport::request(
        gsh_core::wire::cmd_request(wire, tab_id.or_else(self_tab_id).as_deref(), Some(args)),
        Duration::from_secs(60),
    )
    .map_err(|error| {
        CliError::JsonFailure(json!({"kind":"connection_failed","message":error.to_string()}))
    })?;
    if response.is_ok() {
        let data = response.data();
        let output = if matches!(wire, "http-list" | "http-run") {
            json!({"ok":data})
        } else {
            data
        };
        Ok(Some(format!("{output}\n")))
    } else {
        let error = response.error_value();
        let error = if error.is_object() {
            error
        } else {
            json!({"kind":"error","message":response.error_text()})
        };
        Err(CliError::JsonFailure(error))
    }
}

fn ipc_command(
    wire: &str,
    mut args: Value,
    tab_id: Option<String>,
    json_output: bool,
) -> Result<Option<String>, CliError> {
    if wire == "note-add" && args.get("body").and_then(Value::as_str) == Some("-") {
        let mut body = String::new();
        std::io::stdin()
            .read_to_string(&mut body)
            .map_err(|error| CliError::App(format!("could not read stdin: {error}")))?;
        if let Some(object) = args.as_object_mut() {
            object.insert("body".into(), Value::String(body));
        }
    }
    for key in ["path", "out"] {
        if let Some(path) = args
            .get(key)
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
        {
            if let Some(object) = args.as_object_mut() {
                object.insert(key.into(), Value::String(resolve_path(&path)));
            }
        }
    }
    if wire == "panel-screenshot" {
        if let Some(target) = args
            .get("target")
            .and_then(Value::as_str)
            .filter(|target| {
                !target.starts_with("f:") && target.to_ascii_lowercase().ends_with(".panel")
            })
            .map(resolve_path)
        {
            if let Some(object) = args.as_object_mut() {
                object.insert("target".into(), Value::String(target));
            }
        }
    }
    if let Some(path) = args
        .get("notebook")
        .and_then(Value::as_str)
        .map(str::to_owned)
    {
        if let Some(object) = args.as_object_mut() {
            object.insert("notebook".into(), Value::String(resolve_path(&path)));
        }
    }
    let timeout = if wire == "panel-screenshot" {
        Duration::from_secs(20)
    } else {
        DEFAULT_TIMEOUT
    };
    let response = call_with_timeout(
        cmd_request(wire, tab_id.or_else(self_tab_id).as_deref(), Some(args)),
        timeout,
    )?;
    let data = response.data();
    let output = match wire {
        "redis-browse" | "mongo-browse" => format!("{}\n", json!({"ok": data})),
        "orchestrate" | "list-tasks" if json_output => format!("{data}\n"),
        "read-task" => return print_read_output(&data, json_output),
        "list-tasks" => format_task_list(&data),
        "run-task" | "stop-task" | "restart-task" | "send-task-key" => {
            if json_output {
                format!("{data}\n")
            } else {
                let id = data
                    .get("taskId")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let status = if data.get("running").and_then(Value::as_bool) == Some(true) {
                    "running"
                } else {
                    "stopped"
                };
                format!("{id}: {status}\n")
            }
        }
        "note-add" => {
            let path = data.get("path").and_then(Value::as_str).unwrap_or_default();
            if json_output {
                format!("{}\n", json!({"path":path}))
            } else {
                format!("{path}\n")
            }
        }
        "note-list" if json_output => format!("{data}\n"),
        "note-list" => format!(
            "{}\n",
            data.as_array()
                .map(|items| items
                    .iter()
                    .map(|item| format!(
                        "{}  [{}]  {}",
                        item.get("title")
                            .and_then(Value::as_str)
                            .unwrap_or_default(),
                        item.get("tags")
                            .and_then(Value::as_array)
                            .map(|tags| tags
                                .iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join(", "))
                            .unwrap_or_default(),
                        item.get("path").and_then(Value::as_str).unwrap_or_default()
                    ))
                    .collect::<Vec<_>>()
                    .join("\n"))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "(no notes)".into())
        ),
        "panel-screenshot" => format!(
            "{}\n",
            data.get("path").and_then(Value::as_str).unwrap_or_default()
        ),
        "orchestrate" => {
            let created = data
                .get("created")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let skipped = data
                .get("skipped")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let closed = data.get("closed").and_then(Value::as_u64).unwrap_or(0);
            let mut lines = Vec::new();
            if closed > 0 {
                lines.push(format!("closed: {closed}"));
            }
            lines.push(format!(
                "created: {}",
                if created.is_empty() {
                    "(none)"
                } else {
                    created.as_str()
                }
            ));
            if !skipped.is_empty() {
                lines.push(format!("skipped: {skipped}"));
            }
            format!("{}\n", lines.join("\n"))
        }
        _ if json_output => format!("{data}\n"),
        _ => "ok\n".to_owned(),
    };
    Ok(Some(output))
}

fn format_task_list(data: &Value) -> String {
    let lines = data
        .as_array()
        .into_iter()
        .flatten()
        .map(|task| {
            let field = |key| task.get(key).and_then(Value::as_str).unwrap_or_default();
            let flag = if task.get("running").and_then(Value::as_bool) == Some(true) {
                "●"
            } else {
                " "
            };
            let output = if task.get("hasOutput").and_then(Value::as_bool) == Some(true) {
                "  [output]"
            } else {
                ""
            };
            format!(
                "{flag} {:<16} {:<9} {}{output}\n",
                field("id"),
                field("source"),
                field("label")
            )
        })
        .collect::<String>();
    if lines.is_empty() {
        "(none)\n".to_owned()
    } else {
        lines
    }
}

fn panel_new(template: &str, raw_path: &str) -> Result<Option<String>, CliError> {
    let bytes = crate::skills::template(template).ok_or_else(|| {
        CliError::usage(format!(
            "gsh panel new: unknown template {template} (available: dashboard, list-detail, form)"
        ))
    })?;
    let path = resolve_path(raw_path);
    let target = std::path::Path::new(&path);
    if target.exists() {
        return Err(CliError::App(format!(
            "{path} already exists (refusing to overwrite)"
        )));
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|error| CliError::App(error.to_string()))?;
    }
    std::fs::write(target, bytes).map_err(|error| CliError::App(error.to_string()))?;
    call(cmd_request(
        "open",
        self_tab_id().as_deref(),
        Some(json!({"path":path})),
    ))?;
    Ok(Some(format!("{path}\n")))
}

fn database_command(
    wire: &str,
    args: Value,
    tab_id: Option<String>,
) -> Result<Option<String>, CliError> {
    let response = transport::request(
        gsh_core::wire::cmd_request(wire, tab_id.or_else(self_tab_id).as_deref(), Some(args)),
        Duration::from_secs(60),
    )
    .map_err(|error| {
        CliError::JsonFailure(json!({
            "kind": "connection_failed",
            "message": error.to_string(),
        }))
    })?;
    if response.is_ok() {
        Ok(Some(format!("{}\n", json!({"ok": response.data()}))))
    } else {
        let error = response.error_value();
        Err(CliError::JsonFailure(error))
    }
}

fn mobile(serve: bool) -> Result<String, CliError> {
    let verb = if serve {
        "mobile-serve"
    } else {
        "mobile-status"
    };
    let data = call(cmd_request(verb, None, None))?.data();
    if !serve {
        return Ok(format!("{data}\n"));
    }
    let ticket = data.get("ticket").and_then(Value::as_str);
    let qr = data.get("qr").and_then(Value::as_str);
    match (ticket, qr) {
        (Some(ticket), Some(qr)) if !ticket.is_empty() && !qr.is_empty() => {
            Ok(format!("Pairing ticket: {ticket}\n{qr}\n"))
        }
        _ => Err(CliError::App("malformed mobile pairing response".into())),
    }
}

fn with_newline(text: &str) -> String {
    if text.ends_with('\n') {
        text.to_string()
    } else {
        format!("{text}\n")
    }
}

/// Envia e exige `ok: true`. O aviso do app vai pro stderr (nunca pro stdout,
/// que pode ser uma linha JSON que agentes parseiam).
fn call(req: Value) -> Result<Response, CliError> {
    call_with_timeout(req, DEFAULT_TIMEOUT)
}

fn call_with_timeout(req: Value, timeout: Duration) -> Result<Response, CliError> {
    let resp = transport::request(req, timeout)?;
    if let Some(w) = resp.warning() {
        eprintln!("gsh: {w}");
    }
    if resp.is_ok() {
        Ok(resp)
    } else {
        Err(CliError::App(resp.error_text()))
    }
}

/// `--json` ecoa o `data` inteiro; sem ele, só o campo `key` (string).
fn print_data(data: &Value, key: &str, json: bool) -> String {
    if json {
        format!("{data}\n")
    } else {
        format!("{}\n", data.get(key).and_then(Value::as_str).unwrap_or(""))
    }
}

fn format_team_send_success(data: &Value, fallback: &str, json: bool) -> String {
    if json {
        format!("{data}\n")
    } else {
        let destination = data.get("to").and_then(Value::as_str).unwrap_or(fallback);
        format!("Sent to {destination}.\n")
    }
}

fn msg(to: &str, text: &str, json: bool) -> Result<String, CliError> {
    let from = self_tab_id().ok_or_else(|| {
        CliError::usage(
            "gsh msg: GSH_TAB_ID is unset — run it inside a GSH terminal \
(the sender is the current tab)",
        )
    })?;
    let resp = call(cmd_request(
        "msg",
        Some(&from),
        Some(json!({"to": to, "text": text})),
    ))?;
    Ok(print_data(&resp.data(), "to", json))
}

fn team_send(to: &str, text: &str, json: bool) -> Result<String, CliError> {
    let from = self_tab_id().ok_or_else(|| {
        CliError::usage("gsh send: GSH_TAB_ID is unset — run it inside a GSH terminal")
    })?;
    let resp = call_with_timeout(
        cmd_request("send", Some(&from), Some(json!({"to": to, "text": text}))),
        Duration::from_secs(45),
    )?;
    Ok(format_team_send_success(&resp.data(), to, json))
}

fn team_peers(json: bool) -> Result<Option<String>, CliError> {
    let from = self_tab_id().ok_or_else(|| {
        CliError::usage("gsh peers: GSH_TAB_ID is unset — run it inside a GSH terminal")
    })?;
    let resp = call(cmd_request("peers", Some(&from), None))?;
    let data = resp.data();
    if json {
        return Ok(Some(format!("{data:#}\n")));
    }
    let Some(entries) = data.as_array() else {
        return Ok(Some("(none)\n".into()));
    };
    if entries.is_empty() {
        return Ok(Some("(none)\n".into()));
    }
    let lines = entries
        .iter()
        .filter_map(|entry| entry.get("label").and_then(Value::as_str))
        .collect::<Vec<_>>();
    Ok((!lines.is_empty()).then(|| format!("{}\n", lines.join("\n"))))
}

fn deliver(to: &str, file: &str, note: &str, json: bool) -> Result<String, CliError> {
    let from = self_tab_id().ok_or_else(|| {
        CliError::usage("gsh deliver: GSH_TAB_ID is unset — run it inside a GSH terminal")
    })?;
    // O app tem cwd próprio: manda o caminho absoluto.
    let resp = call(cmd_request(
        "deliver",
        Some(&from),
        Some(json!({"to": to, "path": resolve_path(file), "text": note})),
    ))?;
    Ok(print_data(&resp.data(), "to", json))
}

fn new_tab(
    cwd: Option<String>,
    title: Option<String>,
    split: Option<&str>,
    target: &Target,
    json: bool,
) -> Result<String, CliError> {
    let cwd = resolve_path(&cwd.unwrap_or_else(|| {
        std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| ".".to_string())
    }));
    let mut args = Map::new();
    args.insert("cwd".into(), json!(cwd));
    if let Some(t) = title.filter(|t| !t.is_empty()) {
        args.insert("title".into(), json!(t));
    }
    if let Some(s) = split {
        args.insert("split".into(), json!(s));
    }
    let tab = target.resolve(self_tab_id());
    let resp = call(cmd_request(
        "new-tab",
        tab.as_deref(),
        Some(Value::Object(args)),
    ))?;
    Ok(print_data(&resp.data(), "tabId", json))
}

fn close_tab(label: Option<String>, target: &Target, json: bool) -> Result<String, CliError> {
    let mut args = Map::new();
    if let Some(t) = label {
        args.insert("target".into(), json!(t));
    }
    // Sem alvo posicional, o app cai na própria tab ($GSH_TAB_ID).
    let tab = target.resolve(self_tab_id());
    let resp = call(cmd_request(
        "close-tab",
        tab.as_deref(),
        Some(Value::Object(args)),
    ))?;
    Ok(print_data(&resp.data(), "tabId", json))
}

fn list_tabs(target: &Target, json: bool) -> Result<Option<String>, CliError> {
    // O verbo é `list-tabs`, o comando de wire continua `list-panes`.
    let tab = target.resolve(self_tab_id());
    let resp = call(cmd_request("list-panes", tab.as_deref(), None))?;
    let data = resp.data_list();
    if json {
        return Ok(Some(format!("{:#}\n", Value::Array(data))));
    }
    if data.is_empty() {
        return Ok(Some("(none)\n".to_string()));
    }
    // Lista não vazia só de entradas que não são objeto: o original não imprime nada.
    let lines = format_tab_list(&data);
    Ok((!lines.is_empty()).then(|| format!("{}\n", lines.join("\n"))))
}

fn list_workspaces(json: bool) -> Result<Option<String>, CliError> {
    let resp = call(cmd_request(
        "list-workspaces",
        self_tab_id().as_deref(),
        None,
    ))?;
    let data = resp.data_list();
    if json {
        return Ok(Some(format!("{:#}\n", Value::Array(data))));
    }
    if data.is_empty() {
        return Ok(Some("(none)\n".to_owned()));
    }
    let lines = data
        .iter()
        .filter(|entry| entry.is_object())
        .map(|entry| {
            let name = entry.get("name").and_then(Value::as_str).unwrap_or("");
            let tabs = entry
                .get("tabs")
                .map(|v| v.to_string())
                .unwrap_or_else(|| "0".into());
            let path = entry.get("path").and_then(Value::as_str).unwrap_or("");
            format!(
                "{name:<18} {tabs_with_label:<9} {path}",
                tabs_with_label = format!("{tabs} tabs")
            )
        })
        .collect::<Vec<_>>();
    Ok((!lines.is_empty()).then(|| format!("{}\n", lines.join("\n"))))
}

fn workspace_target(target: Option<&str>) -> Option<String> {
    target.map(|target| {
        if target.starts_with('~')
            || target.starts_with('.')
            || target.contains('/')
            || target.contains('\\')
        {
            resolve_path(target)
        } else {
            target.to_owned()
        }
    })
}

fn new_workspace(
    path: &str,
    host: Option<&str>,
    name: Option<&str>,
    tab_id: Option<&str>,
    json: bool,
) -> Result<String, CliError> {
    let path = if host.is_some_and(|host| !host.is_empty()) {
        path.to_owned()
    } else {
        resolve_path(path)
    };
    let mut args = Map::new();
    args.insert("path".into(), json!(path));
    if let Some(host) = host.filter(|host| !host.is_empty()) {
        args.insert("host".into(), json!(host));
    }
    if let Some(name) = name.filter(|name| !name.is_empty()) {
        args.insert("name".into(), json!(name));
    }
    let timeout = if host.is_some_and(|host| !host.is_empty()) {
        Duration::from_secs(45)
    } else {
        DEFAULT_TIMEOUT
    };
    let resp = call_with_timeout(
        cmd_request(
            "new-workspace",
            tab_id.map(str::to_owned).or_else(self_tab_id).as_deref(),
            Some(Value::Object(args)),
        ),
        timeout,
    )?;
    let data = resp.data();
    if json {
        Ok(format!("{data}\n"))
    } else {
        Ok(format!(
            "{}\n",
            data.get("id").and_then(Value::as_str).unwrap_or("")
        ))
    }
}

fn close_workspace(
    target: Option<&str>,
    tab_id: Option<&str>,
    json: bool,
) -> Result<String, CliError> {
    let mut args = Map::new();
    if let Some(target) = workspace_target(target).filter(|target| !target.is_empty()) {
        args.insert("target".into(), json!(target));
    }
    let resp = call(cmd_request(
        "close-workspace",
        tab_id.map(str::to_owned).or_else(self_tab_id).as_deref(),
        Some(Value::Object(args)),
    ))?;
    let data = resp.data();
    if json {
        Ok(format!("{data}\n"))
    } else {
        Ok(format!(
            "{}\n",
            data.get("id").and_then(Value::as_str).unwrap_or("")
        ))
    }
}

fn rename_workspace(
    target: Option<&str>,
    name: &str,
    tab_id: Option<&str>,
    json: bool,
) -> Result<String, CliError> {
    let mut args = Map::new();
    if let Some(target) = workspace_target(target).filter(|target| !target.is_empty()) {
        args.insert("target".into(), json!(target));
    }
    args.insert("name".into(), json!(name));
    let resp = call(cmd_request(
        "rename-workspace",
        tab_id.map(str::to_owned).or_else(self_tab_id).as_deref(),
        Some(Value::Object(args)),
    ))?;
    let data = resp.data();
    if json {
        Ok(format!("{data}\n"))
    } else {
        Ok(format!(
            "{}\n",
            data.get("id").and_then(Value::as_str).unwrap_or("")
        ))
    }
}

fn run_exec(
    command: &str,
    cwd: Option<&str>,
    timeout: Option<u64>,
    tab_id: Option<&str>,
    json_output: bool,
) -> Result<(), CliError> {
    let cwd = cwd.map(resolve_path).or_else(|| {
        std::env::current_dir()
            .ok()
            .map(|path| path.to_string_lossy().into_owned())
    });
    let mut args = Map::new();
    args.insert("command".into(), json!(command));
    if let Some(cwd) = cwd {
        args.insert("cwd".into(), json!(cwd));
    }
    if let Some(timeout) = timeout {
        args.insert("timeout".into(), json!(timeout));
    }
    let timeout_seconds = match timeout.unwrap_or(60) {
        0 => 60,
        seconds => seconds,
    };
    let resp = call_with_timeout(
        cmd_request(
            "exec",
            tab_id.map(str::to_owned).or_else(self_tab_id).as_deref(),
            Some(Value::Object(args)),
        ),
        Duration::from_secs(timeout_seconds.saturating_add(5)),
    )?;
    let mut data = resp.data();
    let code = data.get("code").and_then(Value::as_i64).unwrap_or(1) as i32;
    if json_output {
        if let Value::Object(fields) = &mut data {
            fields.insert("ok".into(), json!(code == 0));
        }
        println!("{data}");
    } else {
        for (key, stderr) in [("stdout", false), ("stderr", true)] {
            if let Some(text) = data
                .get(key)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
            {
                if stderr {
                    eprint!("{text}");
                } else {
                    print!("{text}");
                }
                if !text.ends_with('\n') {
                    if stderr {
                        eprintln!();
                    } else {
                        println!();
                    }
                }
            }
        }
        if data.get("timedOut") == Some(&Value::Bool(true)) {
            eprintln!("gsh exec: timed out");
        }
    }
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    if code == 0 {
        Ok(())
    } else {
        Err(CliError::CommandExit(code))
    }
}

fn send_to_tab(text: &str, enter: bool, target: &Target) -> Result<Option<String>, CliError> {
    let tab_id = target.resolve(self_tab_id()).ok_or_else(|| {
        CliError::usage(
            "gsh: no target — pass --tab-id <id> or run inside a GSH \
terminal (GSH_TAB_ID is unset). Use `gsh list-tabs`.",
        )
    })?;
    let response = write_once(&tab_id, text)?;
    if enter {
        let data = response.data();
        let destination = data.get("tabId").and_then(Value::as_str).unwrap_or(&tab_id);
        write_once(destination, "\r")?;
    }
    Ok(None)
}

fn send_keys_to_tab(keys: &[String], target: &Target) -> Result<Option<String>, CliError> {
    let tab_id = target.resolve(self_tab_id()).ok_or_else(|| {
        CliError::usage(
            "gsh: no target — pass --tab-id <id> or run inside a GSH \
terminal (GSH_TAB_ID is unset). Use `gsh list-tabs`.",
        )
    })?;
    let mut bytes = Vec::new();
    for key in keys {
        let sequence = crate::args::resolve_key(key)
            .ok_or_else(|| CliError::usage(format!("gsh send-key: unknown key \"{key}\"")))?;
        bytes.extend_from_slice(sequence.as_bytes());
    }
    write_once(&tab_id, &String::from_utf8_lossy(&bytes))?;
    Ok(None)
}

fn write_once(tab_id: &str, text: &str) -> Result<Response, CliError> {
    call(cmd_request(
        "write",
        Some(tab_id),
        Some(json!({"data": encode_base64(text.as_bytes())})),
    ))
}

fn read_tab(
    label: Option<String>,
    lines: Option<u64>,
    offset: Option<u64>,
    from_start: bool,
    target: &Target,
    json: bool,
) -> Result<Option<String>, CliError> {
    let mut args = Map::new();
    if let Some(t) = label {
        args.insert("target".into(), json!(t));
    }
    if let Some(n) = lines {
        args.insert("lines".into(), json!(n));
    }
    if let Some(n) = offset {
        args.insert("offset".into(), json!(n));
    }
    if from_start {
        args.insert("fromStart".into(), json!(true));
    }
    let tab = target.resolve(self_tab_id());
    let resp = call(cmd_request(
        "read-pane",
        tab.as_deref(),
        Some(Value::Object(args)),
    ))?;
    print_read_output(&resp.data(), json)
}

fn print_read_output(data: &Value, json: bool) -> Result<Option<String>, CliError> {
    if json {
        return Ok(Some(format!("{data}\n")));
    }
    let encoded = data.get("text").and_then(Value::as_str).unwrap_or("");
    let text =
        decode_base64_utf8(encoded).map_err(|()| CliError::App("malformed payload".to_string()))?;
    if data.get("truncated") == Some(&Value::Bool(true)) {
        eprintln!("gsh: output truncated (server cap 2000 lines/read — page with --offset)");
    }
    Ok((!text.is_empty()).then(|| format!("{text}\n")))
}

fn rename_tab(
    label: Option<String>,
    title: &str,
    target: &Target,
    json: bool,
) -> Result<String, CliError> {
    let mut args = Map::new();
    if let Some(t) = label {
        args.insert("target".into(), json!(t));
    }
    args.insert("title".into(), json!(title));
    let tab = target.resolve(self_tab_id());
    let resp = call(cmd_request(
        "rename-tab",
        tab.as_deref(),
        Some(Value::Object(args)),
    ))?;
    Ok(print_data(&resp.data(), "tabId", json))
}

fn interrupt_tab(
    label: Option<String>,
    force: bool,
    target: &Target,
    json: bool,
) -> Result<String, CliError> {
    let mut args = Map::new();
    if let Some(t) = label {
        args.insert("target".into(), json!(t));
    }
    if force {
        args.insert("force".into(), json!(true));
    }
    let tab = target.resolve(self_tab_id());
    let resp = call(cmd_request(
        "interrupt",
        tab.as_deref(),
        Some(Value::Object(args)),
    ))?;
    Ok(print_data(&resp.data(), "tabId", json))
}

fn wait_idle(label: Option<String>, target: &Target, json: bool) -> Result<String, CliError> {
    let mut args = Map::new();
    if let Some(t) = label {
        args.insert("target".into(), json!(t));
    }
    let tab = target.resolve(self_tab_id());
    let resp = call_with_timeout(
        cmd_request("wait-idle", tab.as_deref(), Some(Value::Object(args))),
        Duration::from_secs(45),
    )?;
    Ok(print_data(&resp.data(), "tabId", json))
}

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_char(idx: usize) -> char {
    BASE64_ALPHABET
        .get(idx)
        .copied()
        .map(char::from)
        .unwrap_or('A')
}

fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk.first().copied().unwrap_or(0) as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(b64_char((n >> 18) & 0x3f));
        out.push(b64_char((n >> 12) & 0x3f));
        if chunk.len() > 1 {
            out.push(b64_char((n >> 6) & 0x3f));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(b64_char(n & 0x3f));
        } else {
            out.push('=');
        }
    }
    out
}

fn b64_val(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte - b'A')),
        b'a'..=b'z' => Some(u32::from(byte - b'a' + 26)),
        b'0'..=b'9' => Some(u32::from(byte - b'0' + 52)),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn decode_base64_utf8(encoded: &str) -> Result<String, ()> {
    let bytes = encoded.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(());
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.chunks(4) {
        let c0 = chunk.first().copied().ok_or(())?;
        let c1 = chunk.get(1).copied().ok_or(())?;
        let c2 = chunk.get(2).copied().ok_or(())?;
        let c3 = chunk.get(3).copied().ok_or(())?;
        let v0 = b64_val(c0).ok_or(())?;
        let v1 = b64_val(c1).ok_or(())?;
        let v2 = if c2 == b'=' {
            0
        } else {
            b64_val(c2).ok_or(())?
        };
        let v3 = if c3 == b'=' {
            0
        } else {
            b64_val(c3).ok_or(())?
        };
        if c2 == b'=' && c3 != b'=' {
            return Err(());
        }
        let triple = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((triple >> 16) & 0xff) as u8);
        if c2 != b'=' {
            out.push(((triple >> 8) & 0xff) as u8);
        }
        if c3 != b'=' {
            out.push((triple & 0xff) as u8);
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

#[cfg(test)]
mod team_send_output_tests {
    use super::{decode_base64_utf8, encode_base64, format_team_send_success};
    use serde_json::json;

    #[test]
    fn successful_send_prints_confirmation_and_json_keeps_flutter_data() {
        let data = json!({"from": "t1", "to": "beta/worker", "team": true});
        assert_eq!(
            format_team_send_success(&data, "ignored", false),
            "Sent to beta/worker.\n"
        );
        assert_eq!(
            format_team_send_success(&data, "ignored", true),
            "{\"from\":\"t1\",\"team\":true,\"to\":\"beta/worker\"}\n"
        );
    }

    #[test]
    fn base64_codec_roundtrips_utf8_and_rejects_malformed() {
        assert_eq!(encode_base64("olá mundo".as_bytes()), "b2zDoSBtdW5kbw==");
        assert_eq!(encode_base64(b"npm test"), "bnBtIHRlc3Q=");
        assert_eq!(encode_base64(b"\r"), "DQ==");
        assert_eq!(
            decode_base64_utf8("bGluaGExCmxpbmhhMg==").unwrap(),
            "linha1\nlinha2"
        );
        assert!(decode_base64_utf8("abc").is_err());
        assert!(decode_base64_utf8("ab=c").is_err());
    }
}
