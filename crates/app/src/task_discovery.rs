//! Descoberta automática de tasks e geração de tarefas Compose.

use std::collections::BTreeSet;
use std::path::Path;

use crate::tasks::{strip_jsonc, TaskDefinition};

/// Tasks dos manifests mais comuns. Definições em `.gsh/tasks.json` têm
/// precedência por ID, como no discovery Flutter.
pub fn discover(root: &Path) -> Vec<TaskDefinition> {
    let mut tasks = Vec::new();
    if let Ok(text) = std::fs::read_to_string(root.join("package.json")) {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(gsh_core::strip_bom(&text)) {
            if let Some(scripts) = json.get("scripts").and_then(serde_json::Value::as_object) {
                for name in scripts.keys() {
                    tasks.push(detected(
                        format!("npm:{name}"),
                        name,
                        "npm",
                        vec!["run".into(), name.clone()],
                        root,
                    ));
                }
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string(root.join("composer.json")) {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(gsh_core::strip_bom(&text)) {
            if let Some(scripts) = json.get("scripts").and_then(serde_json::Value::as_object) {
                for name in scripts.keys() {
                    tasks.push(detected(
                        format!("composer:{name}"),
                        name,
                        "composer",
                        vec!["run-script".into(), name.clone()],
                        root,
                    ));
                }
            }
        }
    }
    if root.join("Cargo.toml").is_file() {
        for (label, args) in [
            ("build", vec!["build"]),
            ("test", vec!["test"]),
            ("check", vec!["check"]),
        ] {
            tasks.push(detected(
                format!("cargo:{label}"),
                label,
                "cargo",
                args.into_iter().map(str::to_owned).collect(),
                root,
            ));
        }
    }
    for manifest in ["Makefile", "makefile", "GNUmakefile"] {
        if let Ok(text) = std::fs::read_to_string(root.join(manifest)) {
            let text = gsh_core::strip_bom(&text);
            tasks.extend(make_targets(text).into_iter().map(|name| {
                detected(
                    format!("make:{name}"),
                    &name,
                    "make",
                    vec![name.clone()],
                    root,
                )
            }));
            break;
        }
    }
    if let Ok(text) = std::fs::read_to_string(root.join("pubspec.yaml")) {
        if gsh_core::strip_bom(&text)
            .lines()
            .any(|line| line.trim_start().starts_with("flutter:"))
            || text.contains("sdk: flutter")
        {
            tasks.push(detected(
                "flutter:run".into(),
                "run",
                "flutter",
                vec!["run".into()],
                root,
            ));
            tasks.push(detected(
                "flutter:test".into(),
                "test",
                "flutter",
                vec!["test".into()],
                root,
            ));
        }
    }
    tasks
}

fn detected(
    id: String,
    label: &str,
    command: &str,
    args: Vec<String>,
    root: &Path,
) -> TaskDefinition {
    TaskDefinition {
        id,
        label: label.to_owned(),
        command: command.to_owned(),
        args,
        cwd: Some(root.to_string_lossy().into_owned()),
        interactive_keys: Vec::new(),
        profiles: Vec::new(),
    }
}

fn make_targets(input: &str) -> Vec<String> {
    let mut targets = BTreeSet::new();
    let mut phony = BTreeSet::new();
    for raw in input.lines() {
        if raw.starts_with('\t') {
            continue;
        }
        let line = raw.split('#').next().unwrap_or("").trim();
        if let Some(rest) = line.strip_prefix(".PHONY:") {
            phony.extend(rest.split_whitespace().map(str::to_owned));
            continue;
        }
        if line.starts_with('\t') || line.starts_with('.') || line.contains('=') {
            continue;
        }
        if let Some((left, _)) = line.split_once(':') {
            for target in left
                .split_whitespace()
                .filter(|s| !s.is_empty() && !s.contains('%'))
            {
                targets.insert(target.to_owned());
            }
        }
    }
    if !phony.is_empty() {
        targets.retain(|target| phony.contains(target));
    }
    targets.into_iter().collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposeEngine {
    Docker,
    DockerLegacy,
    Podman,
    PodmanLegacy,
}

impl ComposeEngine {
    pub fn command(self) -> &'static str {
        match self {
            Self::Docker => "docker",
            Self::DockerLegacy => "docker-compose",
            Self::Podman => "podman",
            Self::PodmanLegacy => "podman-compose",
        }
    }
    fn prefix(self) -> &'static [&'static str] {
        match self {
            Self::Docker | Self::Podman => &["compose"],
            _ => &[],
        }
    }
}

pub fn compose_services(input: &str, path: &Path, workspace: &Path) -> Option<Vec<String>> {
    let path = path.canonicalize().ok()?;
    let workspace = workspace.canonicalize().ok()?;
    if !path.starts_with(&workspace)
        || !matches!(
            path.extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("yml" | "yaml")
        )
    {
        return None;
    }
    let docs = yaml_rust::YamlLoader::load_from_str(input).ok()?;
    let services = docs
        .first()?
        .as_hash()?
        .get(&yaml_rust::Yaml::from_str("services"))?
        .as_hash()?;
    let names = services
        .keys()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    (!names.is_empty()).then_some(names)
}

pub fn compose_task_json(
    engine: ComposeEngine,
    file: &Path,
    workspace: &Path,
    services: &[String],
) -> Vec<serde_json::Value> {
    let rel_file = file.strip_prefix(workspace).unwrap_or(file);
    let dir = rel_file.parent().unwrap_or_else(|| Path::new("."));
    let compose_file = rel_file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    services.iter().map(|service| {
        let mut args = engine.prefix().to_vec();
        args.extend(["-f", compose_file]);
        serde_json::json!({
            "label": service, "cwd": dir.to_string_lossy(), "command": engine.command(),
            "args": args, "kind": "watch", "preview": false,
            "profiles": [
                {"name":"up","args":["up","-d",service]},
                {"name":"build","args":["build",service]},
                {"name":"recreate","args":["up","-d","--force-recreate","--no-deps",service]},
                {"name":"recreate-deps","args":["up","-d","--force-recreate","--always-recreate-deps",service]}
            ]
        })
    }).collect()
}

pub fn merge_compose_tasks(
    existing: &str,
    generated: &[serde_json::Value],
) -> Result<(String, Vec<String>), String> {
    if existing.trim().is_empty() {
        let root = serde_json::json!({"tasks": generated});
        return serde_json::to_string_pretty(&root)
            .map(|text| (format!("{text}\n"), Vec::new()))
            .map_err(|error| error.to_string());
    }
    let root: serde_json::Value = serde_json::from_str(&strip_jsonc(existing)?)
        .map_err(|error| format!("invalid tasks.json: {error}"))?;
    let object = root
        .as_object()
        .ok_or_else(|| "tasks.json must be an object".to_owned())?;
    if !object.contains_key("tasks") {
        let close =
            root_object_close(existing).ok_or_else(|| "invalid tasks.json object".to_owned())?;
        let mut result = existing.to_owned();
        let mut insertion = close;
        if !object.is_empty() {
            let last = last_json_value_byte(existing.get(..close).unwrap_or(""));
            let comma_at = last + 1;
            result.insert(comma_at, ',');
            insertion += 1;
        }
        let serialized = serde_json::to_string_pretty(&serde_json::json!(generated))
            .map_err(|error| error.to_string())?;
        result.insert_str(insertion, &format!("\n  \"tasks\": {serialized}\n"));
        return Ok((result, Vec::new()));
    }
    let tasks = object
        .get("tasks")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "tasks.json tasks must be an array".to_owned())?;
    let mut conflicts = Vec::new();
    let mut additions = Vec::new();
    for next in generated {
        let Some(label) = next.get("label").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let current = tasks
            .iter()
            .find(|task| task.get("label").and_then(serde_json::Value::as_str) == Some(label));
        if let Some(current) = current {
            if is_same_compose_task(current, next) {
                continue;
            }
            conflicts.push(label.to_owned());
        } else {
            additions.push(next.clone());
        }
    }
    if additions.is_empty() {
        return Ok((existing.to_owned(), conflicts));
    }
    let (open, close) = tasks_array_bounds(existing)
        .ok_or_else(|| "tasks.json tasks must be an array".to_owned())?;
    let body = existing.get(open + 1..close).unwrap_or("");
    let last = last_json_value_byte(body);
    let mut result = existing.to_owned();
    let mut insertion = close;
    if !tasks.is_empty() && !body.get(last..).unwrap_or("").trim_start().starts_with(',') {
        let comma_at = open + 1 + last + 1;
        result.insert(comma_at, ',');
        insertion += 1;
    }
    let pretty = additions
        .iter()
        .map(|value| {
            serde_json::to_string_pretty(value).map(|json| {
                json.lines()
                    .map(|line| format!("    {line}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?
        .join(",\n");
    result.insert_str(insertion, &format!("\n{pretty}\n  "));
    Ok((result, conflicts))
}

fn is_same_compose_task(current: &serde_json::Value, generated: &serde_json::Value) -> bool {
    let same_command = current.get("command") == generated.get("command");
    fn file_arg(task: &serde_json::Value) -> Option<String> {
        let args = task.get("args")?.as_array()?;
        let index = args.iter().position(|arg| {
            arg.as_str()
                .is_some_and(|value| value == "-f" || value == "--file")
        })?;
        args.get(index + 1)?.as_str().map(str::to_owned)
    }
    same_command && file_arg(current).is_some() && file_arg(current) == file_arg(generated)
}

fn root_object_close(source: &str) -> Option<usize> {
    let bytes = source.as_bytes();
    let (mut index, mut depth, mut string, mut escape) = (0, 0isize, false, false);
    while index < bytes.len() {
        let byte = *bytes.get(index)?;
        if string {
            if escape {
                escape = false;
            } else if byte == b'\\' {
                escape = true;
            } else if byte == b'"' {
                string = false;
            }
            index += 1;
            continue;
        }
        if byte == b'"' {
            string = true;
            index += 1;
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'/') {
            index += 2;
            while bytes.get(index).is_some_and(|b| *b != b'\n') {
                index += 1;
            }
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
            index += 2;
            while index + 1 < bytes.len()
                && !(bytes.get(index) == Some(&b'*') && bytes.get(index + 1) == Some(&b'/'))
            {
                index += 1;
            }
            index += 2;
            continue;
        }
        if byte == b'{' {
            depth += 1;
        }
        if byte == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
        index += 1;
    }
    None
}

fn tasks_array_bounds(source: &str) -> Option<(usize, usize)> {
    let bytes = source.as_bytes();
    let (mut i, mut depth, mut string, mut escape) = (0, 0isize, false, false);
    let mut tasks_colon = None;
    while i < bytes.len() {
        let byte = *bytes.get(i)?;
        if string {
            if escape {
                escape = false;
            } else if byte == b'\\' {
                escape = true;
            } else if byte == b'"' {
                string = false;
                if depth == 1 && source.get(i.saturating_sub(6)..i + 1) == Some("\"tasks\"") {
                    let mut cursor = i + 1;
                    while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                        cursor += 1;
                    }
                    if bytes.get(cursor) == Some(&b':') {
                        tasks_colon = Some(cursor);
                    }
                }
            }
            i += 1;
            continue;
        }
        if byte == b'"' {
            string = true;
            i += 1;
            continue;
        }
        if byte == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i += 2;
            while bytes.get(i).is_some_and(|b| *b != b'\n') {
                i += 1;
            }
            continue;
        }
        if byte == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len()
                && !(bytes.get(i) == Some(&b'*') && bytes.get(i + 1) == Some(&b'/'))
            {
                i += 1;
            }
            i += 2;
            continue;
        }
        if byte == b'{' {
            depth += 1;
        }
        if byte == b'}' {
            depth -= 1;
        }
        if Some(i) == tasks_colon {
            let mut cursor = i + 1;
            while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                cursor += 1;
            }
            if bytes.get(cursor) != Some(&b'[') {
                return None;
            }
            let open = cursor;
            let (mut nested, mut quoted, mut escaped) = (0isize, false, false);
            cursor += 1;
            while cursor < bytes.len() {
                let current = *bytes.get(cursor)?;
                if quoted {
                    if escaped {
                        escaped = false;
                    } else if current == b'\\' {
                        escaped = true;
                    } else if current == b'"' {
                        quoted = false;
                    }
                } else if current == b'"' {
                    quoted = true;
                } else if current == b'/' && bytes.get(cursor + 1) == Some(&b'/') {
                    cursor += 2;
                    while bytes.get(cursor).is_some_and(|b| *b != b'\n') {
                        cursor += 1;
                    }
                    continue;
                } else if current == b'/' && bytes.get(cursor + 1) == Some(&b'*') {
                    cursor += 2;
                    while cursor + 1 < bytes.len()
                        && !(bytes.get(cursor) == Some(&b'*')
                            && bytes.get(cursor + 1) == Some(&b'/'))
                    {
                        cursor += 1;
                    }
                    cursor += 2;
                    continue;
                } else if current == b'[' {
                    nested += 1;
                } else if current == b']' {
                    if nested == 0 {
                        return Some((open, cursor));
                    }
                    nested -= 1;
                }
                cursor += 1;
            }
            return None;
        }
        i += 1;
    }
    None
}

fn last_json_value_byte(body: &str) -> usize {
    let bytes = body.as_bytes();
    let (mut index, mut last, mut string, mut escape) = (0, 0, false, false);
    while index < bytes.len() {
        let Some(byte) = bytes.get(index).copied() else {
            break;
        };
        if string {
            if escape {
                escape = false;
            } else if byte == b'\\' {
                escape = true;
            } else if byte == b'"' {
                string = false;
                last = index;
            }
            index += 1;
            continue;
        }
        if byte == b'"' {
            string = true;
            last = index;
            index += 1;
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'/') {
            index += 2;
            while bytes.get(index).is_some_and(|b| *b != b'\n') {
                index += 1;
            }
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
            index += 2;
            while index + 1 < bytes.len()
                && !(bytes.get(index) == Some(&b'*') && bytes.get(index + 1) == Some(&b'/'))
            {
                index += 1;
            }
            index += 2;
            continue;
        }
        if !byte.is_ascii_whitespace() {
            last = index;
        }
        index += 1;
    }
    last
}

pub fn write_compose_tasks(
    workspace: &Path,
    generated: &[serde_json::Value],
) -> Result<Vec<String>, String> {
    let directory = workspace.join(".gsh");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let path = directory.join("tasks.json");
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.to_string()),
    };
    let (content, conflicts) = merge_compose_tasks(&existing, generated)?;
    let temp = directory.join(format!("tasks.json.tmp.{}", std::process::id()));
    std::fs::write(&temp, content).map_err(|error| error.to_string())?;
    if let Err(error) = std::fs::rename(&temp, &path) {
        let _ = std::fs::remove_file(&temp);
        return Err(error.to_string());
    }
    Ok(conflicts)
}
