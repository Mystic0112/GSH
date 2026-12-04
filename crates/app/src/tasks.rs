//! Descoberta e execução local de tasks declaradas em `.gsh/tasks.json`.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

const HISTORY_LIMIT: usize = 20;

pub fn workspace_key(root: &Path) -> String {
    std::fs::canonicalize(root).map_or_else(|_| root.to_string_lossy().into_owned(), |path| path.to_string_lossy().into_owned())
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDefinition {
    pub id: String,
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default, rename = "interactiveKeys")]
    pub interactive_keys: Vec<InteractiveKey>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractiveKey { pub label: String, pub key: String }

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRun {
    pub id: String,
    pub task_id: String,
    pub workspace: String,
    pub status: String,
    pub started_at_ms: u128,
    pub finished_at_ms: Option<u128>,
    pub exit_code: Option<i32>,
    pub output: String,
}

#[derive(Default)]
struct State {
    history: VecDeque<TaskRun>,
    children: BTreeMap<String, Arc<Mutex<Child>>>,
    inputs: BTreeMap<String, Arc<Mutex<ChildStdin>>>,
    starting: BTreeSet<(String, String)>,
}

#[derive(Clone, Default)]
pub struct TaskRunner(Arc<Mutex<State>>);

impl TaskRunner {
    pub fn history(&self) -> Vec<TaskRun> {
        self.0.lock().map_or_else(|_| Vec::new(), |s| s.history.iter().cloned().collect())
    }

    pub fn start(&self, definition: TaskDefinition, root: &Path) -> Result<String, String> {
        let cwd = definition.cwd.as_deref().map_or_else(|| root.to_path_buf(), |path| root.join(path));
        if !cwd.is_dir() {
            return Err(format!("task working directory does not exist: {}", cwd.display()));
        }
        let workspace = workspace_key(root);
        let start_key = (workspace.clone(), definition.id.clone());
        {
            let mut state = self.0.lock().map_err(|_| "task state is unavailable".to_owned())?;
            let active = state.history.iter().any(|run| run.task_id == definition.id && run.workspace == workspace && state.children.contains_key(&run.id));
            if active || !state.starting.insert(start_key.clone()) { return Err("task is already running".to_owned()); }
        }
        let mut command = Command::new(&definition.command);
        command.args(&definition.args).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        command.process_group(0);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                if let Ok(mut state) = self.0.lock() { state.starting.remove(&start_key); }
                return Err(format!("cannot start task: {error}"));
            }
        };
        let child_id = child.id();
        let child = Arc::new(Mutex::new(child));
        let id = format!("{}-{child_id}", now_ms());
        let run = TaskRun { id: id.clone(), task_id: definition.id, workspace, status: "running".into(), started_at_ms: now_ms(), finished_at_ms: None, exit_code: None, output: String::new() };
        {
            let mut state = self.0.lock().map_err(|_| "task state is unavailable".to_owned())?;
            state.starting.remove(&start_key);
            state.children.insert(id.clone(), Arc::clone(&child));
            if let Some(input) = child.lock().ok().and_then(|mut process| process.stdin.take()) { state.inputs.insert(id.clone(), Arc::new(Mutex::new(input))); }
            state.history.push_front(run);
            trim_history(&mut state);
        }
        let stdout = child.lock().ok().and_then(|mut c| c.stdout.take());
        let stderr = child.lock().ok().and_then(|mut c| c.stderr.take());
        let runner = self.clone();
        let run_id = id.clone();
        thread::spawn(move || {
            if let Some(stream) = stdout { spawn_reader(stream, runner.clone(), run_id.clone()); }
            if let Some(stream) = stderr { spawn_reader(stream, runner.clone(), run_id.clone()); }
            let result = loop {
                let waited = child.lock().map_err(|_| "task process lock failed".to_owned()).and_then(|mut process| process.try_wait().map_err(|error| error.to_string()));
                match waited {
                    Ok(Some(status)) => break Ok(status),
                    Ok(None) => thread::sleep(std::time::Duration::from_millis(50)),
                    Err(error) => break Err(error),
                }
            };
            runner.finish(&run_id, result);
        });
        Ok(id)
    }

    pub fn cancel(&self, run_id: &str) -> Result<(), String> {
        let child = {
            let mut state = self.0.lock().map_err(|_| "task state is unavailable".to_owned())?;
            let child = state.children.get(run_id).cloned().ok_or_else(|| "task run is not active".to_owned())?;
            let run = state.history.iter_mut().find(|run| run.id == run_id).ok_or_else(|| "task run is not active".to_owned())?;
            run.status = "stopping".into();
            child
        };
        #[cfg(unix)]
        let result = {
            let pid = child.lock().map_err(|_| "task process lock failed".to_owned())?.id();
            i32::try_from(pid).map_err(|_| "task process id is out of range".to_owned()).and_then(|pid| {
                let sent = unsafe { libc::kill(-pid, libc::SIGTERM) };
                if sent == 0 { Ok(()) } else { Err(format!("cannot stop task: {}", std::io::Error::last_os_error())) }
            })
        };
        #[cfg(not(unix))]
        let result = child.lock().map_err(|_| "task process lock failed".to_owned())?.kill().map_err(|e| format!("cannot stop task: {e}"));
        if result.is_err() { if let Ok(mut state) = self.0.lock() { if let Some(run) = state.history.iter_mut().find(|run| run.id == run_id) { run.status = "running".into(); } } }
        result
    }

    pub fn send_key(&self, run_id: &str, key: &str) -> Result<(), String> {
        let input = self.0.lock().map_err(|_| "task state is unavailable".to_owned())?.inputs.get(run_id).cloned().ok_or_else(|| "task run is not active".to_owned())?;
        input.lock().map_err(|_| "task input lock failed".to_owned())?.write_all(key.as_bytes()).map_err(|error| format!("cannot send task input: {error}"))
    }

    pub fn restart(&self, run_id: &str, definition: TaskDefinition, root: PathBuf) -> Result<(), String> {
        self.cancel(run_id)?;
        let runner = self.clone();
        let old_run_id = run_id.to_owned();
        thread::spawn(move || {
            loop {
                let active = runner.0.lock().ok().is_some_and(|state| state.children.contains_key(&old_run_id));
                if !active { break; }
                thread::sleep(std::time::Duration::from_millis(50));
            }
            let _ = runner.start(definition, &root);
        });
        Ok(())
    }

    fn append_output(&self, id: &str, chunk: &str) {
        if let Ok(mut state) = self.0.lock() {
            if let Some(run) = state.history.iter_mut().find(|run| run.id == id) {
                run.output.push_str(chunk);
                if run.output.len() > 256 * 1024 {
                    let mut keep_from = run.output.len() - 256 * 1024;
                    while !run.output.is_char_boundary(keep_from) { keep_from += 1; }
                    run.output.drain(..keep_from);
                }
            }
        }
    }

    fn finish(&self, id: &str, result: Result<std::process::ExitStatus, String>) {
        if let Ok(mut state) = self.0.lock() {
            state.children.remove(id);
            state.inputs.remove(id);
            if let Some(run) = state.history.iter_mut().find(|run| run.id == id) {
                let was_stopping = run.status == "stopping";
                run.finished_at_ms = Some(now_ms());
                run.exit_code = result.as_ref().ok().and_then(std::process::ExitStatus::code);
                run.status = if was_stopping { "stopped" } else { match result { Ok(s) if s.success() => "success", Ok(_) => "failed", Err(_) => "failed" } }.into();
            }
            trim_history(&mut state);
        }
    }
}

fn spawn_reader<R: Read + Send + 'static>(stream: R, runner: TaskRunner, run_id: String) {
    thread::spawn(move || {
        let mut reader = stream;
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(length) => runner.append_output(&run_id, &String::from_utf8_lossy(chunk.get(..length).map_or(&[] as &[u8], |bytes| bytes))),
            }
        }
    });
}

pub fn load(root: &Path) -> Result<Vec<TaskDefinition>, String> {
    let path = root.join(".gsh").join("tasks.json");
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    parse(&content, root)
}

pub fn parse(content: &str, root: &Path) -> Result<Vec<TaskDefinition>, String> {
    let json = strip_jsonc(content)?;
    let value: serde_json::Value = serde_json::from_str(&json).map_err(|e| format!("invalid tasks.json: {e}"))?;
    let object = value.as_object().ok_or_else(|| "tasks.json must be an object".to_owned())?;
    let default_cwd = object.get("cwd").and_then(serde_json::Value::as_str);
    let entries = object.get("tasks").and_then(serde_json::Value::as_array).ok_or_else(|| "tasks.json must contain a tasks array".to_owned())?;
    let mut result = Vec::new();
    for item in entries {
        let Some(row) = item.as_object() else { continue };
        if !visible_on_platform(row.get("platforms")) { continue; }
        let Some(label) = row.get("label").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) else { continue };
        let Some(command) = row.get("command").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) else { continue };
        let args = row.get("args").and_then(serde_json::Value::as_array).into_iter().flatten().filter_map(serde_json::Value::as_str).map(str::to_owned).collect();
        let interactive_keys = row.get("interactiveKeys").and_then(serde_json::Value::as_array).into_iter().flatten().filter_map(|key| Some(InteractiveKey { label: key.get("label")?.as_str()?.to_owned(), key: key.get("key")?.as_str()?.to_owned() })).collect();
        let cwd = row.get("cwd").and_then(serde_json::Value::as_str).or(default_cwd).map(|p| root.join(p).to_string_lossy().into_owned());
        result.push(TaskDefinition { id: format!("json:{label}"), label: label.to_owned(), command: command.to_owned(), args, cwd, interactive_keys });
    }
    Ok(result)
}

fn visible_on_platform(platforms: Option<&serde_json::Value>) -> bool {
    let supported = match platforms {
        Some(serde_json::Value::String(platform)) => vec![platform.as_str()],
        Some(serde_json::Value::Array(platforms)) => platforms.iter().filter_map(serde_json::Value::as_str).collect(),
        _ => return true,
    };
    supported.is_empty() || supported.iter().any(|platform| platform.eq_ignore_ascii_case(std::env::consts::OS))
}

fn strip_jsonc(input: &str) -> Result<String, String> {
    let mut comments_removed = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let (mut string, mut escape) = (false, false);
    while let Some(ch) = chars.next() {
        if string {
            comments_removed.push(ch);
            if escape { escape = false; } else if ch == '\\' { escape = true; } else if ch == '"' { string = false; }
            continue;
        }
        if ch == '"' { string = true; comments_removed.push(ch); continue; }
        if ch == '/' && chars.peek() == Some(&'/') { chars.next(); for c in chars.by_ref() { if c == '\n' { comments_removed.push('\n'); break; } } continue; }
        if ch == '/' && chars.peek() == Some(&'*') { chars.next(); let mut closed = false; while let Some(c) = chars.next() { if c == '*' && chars.peek() == Some(&'/') { chars.next(); closed = true; break; } } if !closed { return Err("unterminated comment in tasks.json".into()); } continue; }
        comments_removed.push(ch);
    }
    let mut out = String::with_capacity(comments_removed.len());
    let mut chars = comments_removed.chars().peekable();
    let (mut string, mut escape) = (false, false);
    while let Some(ch) = chars.next() {
        if string {
            out.push(ch);
            if escape { escape = false; } else if ch == '\\' { escape = true; } else if ch == '"' { string = false; }
            continue;
        }
        if ch == '"' { string = true; out.push(ch); continue; }
        if ch == ',' {
            let mut look = chars.clone();
            while matches!(look.peek(), Some(' ' | '\n' | '\r' | '\t')) { look.next(); }
            if matches!(look.peek(), Some('}' | ']')) { continue; }
        }
        out.push(ch);
    }
    Ok(out)
}

fn now_ms() -> u128 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis()) }

fn trim_history(state: &mut State) {
    while state.history.len() > HISTORY_LIMIT {
        let completed = state.history.iter().rposition(|run| !state.children.contains_key(&run.id));
        let Some(index) = completed else { break };
        state.history.remove(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_flutter_tasks_jsonc_and_resolves_working_directory() {
        let tasks = parse(r#"{ // comment
          "cwd":"packages/app", "tasks":[{"label":"dev","command":"npm","args":["run","dev"], // trailing comma after comment
          },]
        }"#, Path::new("/project")).expect("valid fixture");
        assert_eq!(tasks.first().map(|t| t.id.as_str()), Some("json:dev"));
        assert_eq!(tasks.first().and_then(|t| t.cwd.as_deref()), Some("/project/packages/app"));
    }
    #[test]
    fn rejects_invalid_tasks_document() { assert!(parse("{\"tasks\":false}", Path::new("/p")).is_err()); }

    #[cfg(unix)]
    #[test]
    fn task_runner_streams_output_and_records_exit_status() {
        let root = tempfile::tempdir().expect("temporary workspace");
        let runner = TaskRunner::default();
        let id = runner.start(TaskDefinition { id: "json:echo".into(), label: "echo".into(), command: "sh".into(), args: vec!["-c".into(), "printf streamed".into()], cwd: None, interactive_keys: Vec::new() }, root.path()).expect("task starts");
        for _ in 0..100 {
            let finished = runner.history().iter().find(|run| run.id == id).is_some_and(|run| run.finished_at_ms.is_some() && run.output.contains("streamed"));
            if finished { break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let run = runner.history().into_iter().find(|run| run.id == id).expect("run is retained");
        assert_eq!(run.status, "success");
        assert!(run.output.contains("streamed"));
    }

    #[cfg(unix)]
    #[test]
    fn task_runner_cancels_the_child_process_group() {
        let root = tempfile::tempdir().expect("temporary workspace");
        let runner = TaskRunner::default();
        let id = runner.start(TaskDefinition { id: "json:sleep".into(), label: "sleep".into(), command: "sh".into(), args: vec!["-c".into(), "sleep 10".into()], cwd: None, interactive_keys: Vec::new() }, root.path()).expect("task starts");
        runner.cancel(&id).expect("task stops");
        for _ in 0..100 {
            if runner.history().iter().find(|run| run.id == id).is_some_and(|run| run.finished_at_ms.is_some()) { break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let run = runner.history().into_iter().find(|run| run.id == id).expect("run is retained");
        assert_eq!(run.status, "stopped");
    }
}
