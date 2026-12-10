use gsh_core::status::TurnStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    Idle,
    Working,
    Waiting,
    Done,
}

/// Comando de retomada para sessões paradas cujos IDs vêm de transcripts locais.
/// IDs são validados antes de entrarem no shell; Antigravity não expõe um comando
/// equivalente para retomar uma conversa existente.
pub fn resume_command(harness: &str, session_id: &str) -> Option<String> {
    if session_id.is_empty()
        || session_id.len() > 128
        || !session_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    let command = match harness {
        "claude" | "claudeCode" => "claude --resume",
        "codex" => "codex resume",
        _ => return None,
    };
    Some(format!("{command} {session_id}"))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Sleeping,
    Typing,
    Alert,
    Happy,
}
impl AgentState {
    pub fn from_status(status: TurnStatus, finished: bool) -> Self {
        match status {
            TurnStatus::Working => Self::Working,
            TurnStatus::Waiting => Self::Waiting,
            TurnStatus::Idle if finished => Self::Done,
            TurnStatus::Idle => Self::Idle,
        }
    }
    pub fn pose(self) -> Pose {
        match self {
            Self::Idle => Pose::Sleeping,
            Self::Working => Pose::Typing,
            Self::Waiting => Pose::Alert,
            Self::Done => Pose::Happy,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInput {
    pub pane_id: String,
    pub name: String,
    pub state: AgentState,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub input: AgentInput,
    pub slot: usize,
}
#[derive(Default)]
pub struct Agents {
    pub items: Vec<Agent>,
}
/// Contadores da topbar (`FarmStrip` do Flutter): `Done` conta como parado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FarmCounts {
    pub working: usize,
    pub waiting: usize,
    pub idle: usize,
}
/// Quanto a cena precisa caber: canteiros (um por agente) e vagas no curral (quem dorme).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Need {
    pub plots: i64,
    pub yard: i64,
}
impl Agents {
    pub fn need(&self) -> Need {
        Need {
            plots: self.items.len() as i64,
            yard: self
                .items
                .iter()
                .filter(|a| a.input.state == AgentState::Idle)
                .count() as i64,
        }
    }
    /// Quem ficou além do que o layout comporta pega o primeiro canteiro livre dentro dele.
    pub fn reslot(&mut self, capacity: usize) {
        for i in 0..self.items.len() {
            if self.items.get(i).is_none_or(|a| a.slot < capacity) {
                continue;
            }
            if let Some(free) = (0..capacity).find(|s| !self.items.iter().any(|a| a.slot == *s)) {
                if let Some(agent) = self.items.get_mut(i) {
                    agent.slot = free;
                }
            }
        }
    }
    pub fn counts(&self) -> FarmCounts {
        let mut counts = FarmCounts::default();
        for agent in &self.items {
            match agent.input.state {
                AgentState::Working => counts.working += 1,
                AgentState::Waiting => counts.waiting += 1,
                AgentState::Idle | AgentState::Done => counts.idle += 1,
            }
        }
        counts
    }
    pub fn sync(&mut self, inputs: Vec<AgentInput>) -> bool {
        let old = self.items.clone();
        self.items
            .retain(|a| inputs.iter().any(|i| i.pane_id == a.input.pane_id));
        for input in inputs {
            if let Some(agent) = self
                .items
                .iter_mut()
                .find(|a| a.input.pane_id == input.pane_id)
            {
                agent.input = input;
            } else {
                let slot = (0..)
                    .find(|slot| !self.items.iter().any(|a| a.slot == *slot))
                    .unwrap_or(0);
                self.items.push(Agent { input, slot });
            }
        }
        old != self.items
    }
}

/// Leitura somente leitura dos loops locais gravados pelas CLIs. O hook do GSH
/// continua sendo a fonte do estado "esperando você"; os transcripts cobrem
/// sessões abertas fora do aplicativo.
pub fn transcript_loops(now_ms: i64) -> Vec<gsh_team::FarmLoop> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let mut loops = Vec::new();
    scan_claude(&home.join(".claude/projects"), now_ms, &mut loops);
    scan_codex(&home.join(".codex/sessions"), now_ms, &mut loops);
    scan_antigravity(
        &home.join(".gemini/antigravity-cli/conversation_summaries.db"),
        now_ms,
        &mut loops,
    );
    apply_waiting_hooks(&home.join(".gsh/farm"), &mut loops);
    loops
}

fn scan_antigravity(db_path: &std::path::Path, now_ms: i64, out: &mut Vec<gsh_team::FarmLoop>) {
    use gsh_team::Activity;
    if !db_path.is_file() {
        return;
    }
    let Ok(db) =
        rusqlite::Connection::open_with_flags(db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
    else {
        return;
    };
    let since = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(
        now_ms.saturating_sub(30 * 60 * 1000),
    )
    .map(|t| t.to_utc().format("%Y-%m-%d %H:%M:%S").to_string())
    .unwrap_or_default();
    let Ok(mut query) = db.prepare("SELECT conversation_id,title,preview,status,not_fully_idle,killed,last_modified_time,workspace_uris,parent_conversation_id FROM conversation_summaries WHERE last_modified_time >= ?1 ORDER BY last_modified_time DESC LIMIT 200") else { return };
    let Ok(rows) = query.query_map([since], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, i64>(4).unwrap_or(0),
            row.get::<_, i64>(5).unwrap_or(0),
            row.get::<_, Option<String>>(6)?,
            row.get::<_, Option<String>>(7)?,
            row.get::<_, Option<String>>(8)?,
        ))
    }) else {
        return;
    };
    for row in rows.flatten() {
        let (Some(id), title, preview, status, busy, killed, last, workspace, parent) = row else {
            continue;
        };
        if killed != 0 {
            continue;
        }
        let last_seen = last
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(&s.replace(' ', "T")).ok())
            .map_or(now_ms, |t| t.timestamp_millis());
        let mut activity = if busy != 0
            || status
                .as_deref()
                .is_some_and(|s| s != "CASCADE_RUN_STATUS_IDLE")
        {
            Activity::Thinking
        } else {
            Activity::Idle
        };
        if activity == Activity::Idle && now_ms.saturating_sub(last_seen) > 10 * 60 * 1000 {
            activity = Activity::Sleeping;
        }
        let project = workspace
            .as_deref()
            .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
            .and_then(|items| {
                items
                    .into_iter()
                    .find_map(|uri| uri.strip_prefix("file://").map(str::to_owned))
            })
            .unwrap_or_default();
        let label = title
            .filter(|s| !s.trim().is_empty())
            .or(preview)
            .unwrap_or_else(|| project.clone());
        out.push(gsh_team::FarmLoop {
            id,
            parent_id: parent.filter(|s| !s.is_empty()),
            teammate: None,
            harness: "antigravity".into(),
            project,
            title: label,
            agent_type: None,
            activity,
            tool: None,
            output_tokens: 0,
            context_tokens: 0,
            input_tokens: 0,
            cache_read_tokens: 0,
            context_window: 0,
            last_seen_ms: last_seen,
        });
    }
}

fn apply_waiting_hooks(dir: &std::path::Path, loops: &mut [gsh_team::FarmLoop]) {
    for agent in loops {
        let Ok(bytes) = std::fs::read(dir.join(format!("{}.json", agent.id))) else {
            continue;
        };
        let Ok(status) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            continue;
        };
        let Some(ts) = status.get("ts").and_then(|v| v.as_i64()) else {
            continue;
        };
        if status.get("st").and_then(|v| v.as_str()) == Some("waiting") && ts >= agent.last_seen_ms
        {
            agent.activity = gsh_team::Activity::Waiting;
            agent.last_seen_ms = ts;
        }
    }
}

fn scan_claude(root: &std::path::Path, now_ms: i64, out: &mut Vec<gsh_team::FarmLoop>) {
    let Ok(projects) = std::fs::read_dir(root) else {
        return;
    };
    for project in projects.flatten() {
        let Ok(entries) = std::fs::read_dir(project.path()) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|x| x.to_str()) != Some("jsonl") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let Ok(age) = modified.elapsed() else {
                continue;
            };
            if age.as_secs() > 30 * 60 {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some(agent) = parse_claude_transcript(&text, &path, now_ms) {
                let sid = agent.id.clone();
                out.push(agent);
                let subdir = path.parent().unwrap_or(root).join(&sid).join("subagents");
                if let Ok(subs) = std::fs::read_dir(subdir) {
                    for sub in subs.flatten() {
                        let sub_path = sub.path();
                        if sub_path.extension().and_then(|x| x.to_str()) != Some("jsonl") {
                            continue;
                        }
                        let Ok(sub_text) = std::fs::read_to_string(&sub_path) else {
                            continue;
                        };
                        if let Some(mut child) =
                            parse_claude_transcript(&sub_text, &sub_path, now_ms)
                        {
                            child.parent_id = Some(sid.clone());
                            out.push(child);
                        }
                    }
                }
            }
        }
    }
}

fn scan_codex(root: &std::path::Path, now_ms: i64, out: &mut Vec<gsh_team::FarmLoop>) {
    fn walk(dir: &std::path::Path, now_ms: i64, out: &mut Vec<gsh_team::FarmLoop>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, now_ms, out);
                continue;
            }
            if path
                .file_name()
                .and_then(|x| x.to_str())
                .is_none_or(|n| !n.starts_with("rollout-") || !n.ends_with(".jsonl"))
            {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let Ok(age) = modified.elapsed() else {
                continue;
            };
            if age.as_secs() > 30 * 60 {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some(agent) = parse_codex_rollout(&text, &path, now_ms) {
                out.push(agent);
            }
        }
    }
    walk(root, now_ms, out);
}

fn parse_claude_transcript(
    text: &str,
    path: &std::path::Path,
    now_ms: i64,
) -> Option<gsh_team::FarmLoop> {
    use gsh_team::Activity;
    let mut activity = Activity::Idle;
    let mut tool = None;
    let mut title = None;
    let mut project = None;
    let mut context_window = 200_000_i64;
    let mut last_seen_ms = 0_i64;
    let mut usage_by_message = std::collections::HashMap::<String, (i64, i64, i64)>::new();
    let mut context = 0_i64;
    for line in gsh_core::strip_bom(text).lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if let Some(cwd) = v.get("cwd").and_then(|x| x.as_str()) {
            project = Some(cwd.to_owned());
        }
        if matches!(
            v.get("type").and_then(|x| x.as_str()),
            Some("assistant" | "user")
        ) {
            last_seen_ms = v
                .get("timestamp")
                .and_then(|x| x.as_str())
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map_or(last_seen_ms, |time| time.timestamp_millis());
        }
        match v.get("type").and_then(|x| x.as_str()) {
            Some("custom-title") => {
                title = v
                    .get("customTitle")
                    .and_then(|x| x.as_str())
                    .map(str::to_owned)
            }
            Some("assistant") => {
                let msg = v.get("message")?;
                let usage = msg.get("usage");
                if let Some(model) = msg.get("model").and_then(|x| x.as_str()) {
                    let model = model.to_ascii_lowercase();
                    if !model.contains("haiku")
                        && (model.contains("[1m]")
                            || model.contains("opus-4-6")
                            || model.contains("opus-4-7")
                            || model.contains("sonnet-4-6")
                            || model.contains("sonnet-4-7")
                            || model.contains("opus-5")
                            || model.contains("sonnet-5")
                            || model.contains("fable")
                            || model.contains("mythos"))
                    {
                        context_window = 1_000_000;
                    }
                }
                if let Some(id) = msg.get("id").and_then(|x| x.as_str()) {
                    let current = (
                        usage
                            .and_then(|x| x.get("output_tokens"))
                            .and_then(|x| x.as_i64())
                            .unwrap_or(0),
                        usage
                            .and_then(|x| x.get("input_tokens"))
                            .and_then(|x| x.as_i64())
                            .unwrap_or(0),
                        usage
                            .and_then(|x| x.get("cache_read_input_tokens"))
                            .and_then(|x| x.as_i64())
                            .unwrap_or(0),
                    );
                    usage_by_message.insert(id.to_owned(), current);
                    let created = usage
                        .and_then(|x| x.get("cache_creation_input_tokens"))
                        .and_then(|x| x.as_i64())
                        .unwrap_or(0);
                    let current_context =
                        current.1.saturating_add(current.2).saturating_add(created);
                    if current_context > 0 {
                        context = current_context;
                    }
                }
                let content = msg.get("content").and_then(|x| x.as_array());
                let last = content.and_then(|xs| xs.last());
                if last.and_then(|x| x.get("type")).and_then(|x| x.as_str()) == Some("tool_use") {
                    tool = last
                        .and_then(|x| x.get("name"))
                        .and_then(|x| x.as_str())
                        .map(str::to_owned);
                    activity = match tool.as_deref() {
                        Some("Read" | "Glob" | "Grep") => Activity::Reading,
                        Some("Edit" | "Write") => Activity::Editing,
                        Some("Bash") => Activity::Running,
                        Some("WebSearch" | "WebFetch") => Activity::Searching,
                        Some("Agent" | "Task") => Activity::Delegating,
                        Some(_) => Activity::Tooling,
                        None => Activity::Thinking,
                    };
                } else if msg.get("stop_reason").and_then(|x| x.as_str()).is_some() {
                    activity = Activity::Idle;
                    tool = None;
                } else {
                    activity = Activity::Thinking;
                    tool = None;
                }
            }
            _ => {}
        }
    }
    let (output, input, cache) =
        usage_by_message
            .values()
            .fold((0_i64, 0_i64, 0_i64), |sum, usage| {
                (
                    sum.0.saturating_add(usage.0),
                    sum.1.saturating_add(usage.1),
                    sum.2.saturating_add(usage.2),
                )
            });
    let id = path.file_stem()?.to_str()?.to_owned();
    let project = project.unwrap_or_else(|| {
        path.parent()
            .and_then(|p| p.file_name())
            .and_then(|x| x.to_str())
            .unwrap_or_default()
            .to_owned()
    });
    let last_seen_ms = if last_seen_ms == 0 {
        now_ms
    } else {
        last_seen_ms
    };
    if activity == Activity::Idle && now_ms.saturating_sub(last_seen_ms) > 10 * 60 * 1000 {
        activity = Activity::Sleeping;
    }
    Some(gsh_team::FarmLoop {
        id,
        parent_id: None,
        teammate: None,
        harness: "claude".into(),
        title: title.unwrap_or_else(|| project.clone()),
        project,
        agent_type: None,
        activity,
        tool,
        output_tokens: output,
        context_tokens: context,
        input_tokens: input,
        cache_read_tokens: cache,
        context_window,
        last_seen_ms,
    })
}

fn parse_codex_rollout(
    text: &str,
    path: &std::path::Path,
    now_ms: i64,
) -> Option<gsh_team::FarmLoop> {
    use gsh_team::Activity;
    let mut id = None;
    let mut project = None;
    let mut title = None;
    let mut activity = Activity::Idle;
    let mut tool = None;
    let mut output = 0;
    let mut input = 0;
    let mut cache = 0;
    let mut context = 0;
    let mut last_seen_ms = 0_i64;
    for line in gsh_core::strip_bom(text).lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        last_seen_ms = v
            .get("timestamp")
            .and_then(|x| x.as_str())
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map_or(last_seen_ms, |time| time.timestamp_millis());
        let payload = v.get("payload");
        match v.get("type").and_then(|x| x.as_str()) {
            Some("session_meta") => {
                id = payload
                    .and_then(|x| x.get("session_id"))
                    .and_then(|x| x.as_str())
                    .map(str::to_owned);
                project = payload
                    .and_then(|x| x.get("cwd"))
                    .and_then(|x| x.as_str())
                    .map(str::to_owned);
            }
            Some("turn_context") => {
                project = payload
                    .and_then(|x| x.get("cwd"))
                    .and_then(|x| x.as_str())
                    .map(str::to_owned)
            }
            Some("event_msg") => match payload.and_then(|x| x.get("type")).and_then(|x| x.as_str())
            {
                Some("task_started") => activity = Activity::Thinking,
                Some("task_complete" | "turn_aborted") => activity = Activity::Idle,
                Some("token_count") => {
                    let info = payload.and_then(|x| x.get("info"));
                    let usage = info.and_then(|x| x.get("total_token_usage"));
                    output = usage
                        .and_then(|x| x.get("output_tokens"))
                        .and_then(|x| x.as_i64())
                        .unwrap_or(output);
                    input = usage
                        .and_then(|x| x.get("input_tokens"))
                        .and_then(|x| x.as_i64())
                        .unwrap_or(input);
                    cache = usage
                        .and_then(|x| x.get("cached_input_tokens"))
                        .and_then(|x| x.as_i64())
                        .unwrap_or(cache);
                    context = info
                        .and_then(|x| x.get("last_token_usage"))
                        .and_then(|x| x.get("input_tokens"))
                        .and_then(|x| x.as_i64())
                        .unwrap_or(context);
                }
                _ => {}
            },
            Some("response_item") => match payload
                .and_then(|x| x.get("type"))
                .and_then(|x| x.as_str())
            {
                Some("custom_tool_call" | "function_call" | "local_shell_call") => {
                    tool = payload
                        .and_then(|x| x.get("name"))
                        .and_then(|x| x.as_str())
                        .map(str::to_owned);
                    activity = match tool.as_deref() {
                        Some("exec" | "shell" | "local_shell_call") => Activity::Running,
                        Some("apply_patch") => Activity::Editing,
                        Some("wait") => Activity::Thinking,
                        _ => Activity::Tooling,
                    };
                }
                Some(
                    "custom_tool_call_output" | "function_call_output" | "local_shell_call_output",
                ) => {
                    tool = None;
                    activity = Activity::Thinking;
                }
                Some("reasoning") => activity = Activity::Thinking,
                _ => {}
            },
            _ => {}
        }
        if title.is_none() && v.get("type").and_then(|x| x.as_str()) == Some("response_item") {
            title = payload
                .and_then(|x| x.get("item"))
                .and_then(|x| x.get("content"))
                .and_then(|x| x.as_array())
                .and_then(|a| a.first())
                .and_then(|x| x.get("text"))
                .and_then(|x| x.as_str())
                .map(|s| {
                    s.lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(48)
                        .collect()
                });
        }
    }
    let id = id.or_else(|| {
        path.file_stem()?
            .to_str()?
            .split('-')
            .next_back()
            .map(str::to_owned)
    })?;
    let project = project.unwrap_or_default();
    let last_seen_ms = if last_seen_ms == 0 {
        now_ms
    } else {
        last_seen_ms
    };
    if activity == Activity::Idle && now_ms.saturating_sub(last_seen_ms) > 10 * 60 * 1000 {
        activity = Activity::Sleeping;
    }
    Some(gsh_team::FarmLoop {
        id,
        parent_id: None,
        teammate: None,
        harness: "codex".into(),
        title: title.unwrap_or_else(|| project.clone()),
        project,
        agent_type: None,
        activity,
        tool,
        output_tokens: output,
        context_tokens: context,
        input_tokens: input,
        cache_read_tokens: cache,
        context_window: 0,
        last_seen_ms,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn input(id: &str) -> AgentInput {
        AgentInput {
            pane_id: id.into(),
            name: id.into(),
            state: AgentState::Idle,
        }
    }
    #[test]
    fn resume_command_accepts_supported_harnesses_and_rejects_shell_input() {
        assert_eq!(
            resume_command("claude", "session-01").as_deref(),
            Some("claude --resume session-01")
        );
        assert_eq!(
            resume_command("codex", "session_02").as_deref(),
            Some("codex resume session_02")
        );
        assert_eq!(resume_command("antigravity", "session-03"), None);
        assert_eq!(resume_command("claude", "$(touch /tmp/x)"), None);
    }
    #[test]
    fn poses_and_status() {
        assert_eq!(
            AgentState::from_status(TurnStatus::Idle, false).pose(),
            Pose::Sleeping
        );
        assert_eq!(
            AgentState::from_status(TurnStatus::Working, false).pose(),
            Pose::Typing
        );
        assert_eq!(
            AgentState::from_status(TurnStatus::Waiting, false).pose(),
            Pose::Alert
        );
        assert_eq!(
            AgentState::from_status(TurnStatus::Idle, true).pose(),
            Pose::Happy
        );
    }
    #[test]
    fn counts_group_done_with_idle() {
        let mut agents = Agents::default();
        let mut inputs = vec![input("a"), input("b"), input("c"), input("d")];
        inputs[1].state = AgentState::Working;
        inputs[2].state = AgentState::Waiting;
        inputs[3].state = AgentState::Done;
        agents.sync(inputs);
        assert_eq!(
            agents.counts(),
            FarmCounts {
                working: 1,
                waiting: 1,
                idle: 2
            }
        );
    }
    #[test]
    fn need_counts_agents_and_sleepers_and_reslot_fits_capacity() {
        let mut agents = Agents::default();
        let mut inputs: Vec<AgentInput> = (0..8).map(|i| input(&format!("p{i}"))).collect();
        inputs[0].state = AgentState::Working;
        agents.sync(inputs);
        assert_eq!(agents.need(), Need { plots: 8, yard: 7 });
        agents.reslot(6);
        let mut slots: Vec<usize> = agents.items.iter().map(|a| a.slot).collect();
        slots.sort_unstable();
        // o layout encolheu para 6 canteiros: quem estava além pega vaga livre, o resto fica
        assert_eq!(slots.iter().filter(|s| **s < 6).count(), 6);
        assert_eq!(slots.iter().filter(|s| **s >= 6).count(), 2);
    }
    #[test]
    fn slots_stay_and_removed_slot_is_reused() {
        let mut agents = Agents::default();
        agents.sync(vec![input("a"), input("b")]);
        agents.sync(vec![input("b"), input("a")]);
        assert_eq!(
            agents.items.iter().map(|a| a.slot).collect::<Vec<_>>(),
            vec![0, 1]
        );
        agents.sync(vec![input("b"), input("c")]);
        assert_eq!(
            agents.items.iter().map(|a| a.slot).collect::<Vec<_>>(),
            vec![1, 0]
        );
    }

    #[test]
    fn claude_transcript_carries_tool_context_and_usage() {
        let input = r#"{"type":"assistant","cwd":"/work/demo","message":{"id":"m1","model":"claude-sonnet-4-5","content":[{"type":"tool_use","name":"Read"}],"usage":{"input_tokens":120,"cache_read_input_tokens":30,"cache_creation_input_tokens":20,"output_tokens":7}}}"#;
        let loop_ = parse_claude_transcript(input, std::path::Path::new("/tmp/session.jsonl"), 42)
            .expect("loop parsed");
        assert_eq!(loop_.harness, "claude");
        assert_eq!(loop_.project, "/work/demo");
        assert_eq!(loop_.activity, gsh_team::Activity::Reading);
        assert_eq!(loop_.tool.as_deref(), Some("Read"));
        assert_eq!(loop_.context_tokens, 170);
        assert_eq!(loop_.output_tokens, 7);
    }

    #[test]
    fn codex_rollout_uses_session_metadata_and_tool_activity() {
        let input = concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"session_id\":\"abc\",\"cwd\":\"/work/demo\"}}\n",
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call\",\"name\":\"exec\"}}\n"
        );
        let loop_ = parse_codex_rollout(input, std::path::Path::new("rollout-x-abc.jsonl"), 9)
            .expect("loop parsed");
        assert_eq!(loop_.id, "abc");
        assert_eq!(loop_.harness, "codex");
        assert_eq!(loop_.activity, gsh_team::Activity::Running);
        assert_eq!(loop_.tool.as_deref(), Some("exec"));
    }

    #[test]
    fn antigravity_index_is_read_without_writing_and_maps_workspace_and_parent() {
        let temp = tempfile::tempdir().expect("temp dir");
        let db_path = temp.path().join("conversation_summaries.db");
        let db = rusqlite::Connection::open(&db_path).expect("db");
        db.execute_batch("CREATE TABLE conversation_summaries (conversation_id TEXT, title TEXT, preview TEXT, status TEXT, not_fully_idle INTEGER, killed INTEGER, last_modified_time TEXT, workspace_uris TEXT, parent_conversation_id TEXT);")
            .expect("schema");
        db.execute(
            "INSERT INTO conversation_summaries VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            rusqlite::params![
                "child",
                "Review",
                "",
                "CASCADE_RUN_STATUS_ACTIVE",
                1,
                0,
                "2023-11-14 22:13:20+00:00",
                r#"["file:///work/demo"]"#,
                "parent"
            ],
        )
        .expect("row");
        drop(db);
        let mut loops = Vec::new();
        scan_antigravity(&db_path, 1_700_000_000_000, &mut loops);
        let Some(loop_) = loops.first() else {
            panic!("expected a loop")
        };
        assert_eq!(loop_.harness, "antigravity");
        assert_eq!(loop_.parent_id.as_deref(), Some("parent"));
        assert_eq!(loop_.project, "/work/demo");
        assert_eq!(loop_.activity, gsh_team::Activity::Thinking);
    }
}
