//! Agent Client Protocol (ACP): JSON-RPC, uma mensagem por linha.
//!
//! [`Session`] guarda o estado da conversa e só traduz: recebe uma mensagem do agente e
//! devolve os [`ChatEvent`] para a UI e as linhas a responder. Quem lê e escreve é o
//! [`crate::ChatEngine`]. Hoje só o Antigravity (`agy acp`) usa.

use std::collections::HashSet;

use serde_json::{json, Map, Value};

use crate::event::{ChatEvent, CommandOption, ModelOption};

const INITIALIZE_ID: u64 = 0;
const SESSION_ID: u64 = 1;
/// Nomes que a UI trata como cartões próprios do Claude Code.
const RESERVED_TOOLS: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];

/// Quanto dos dados de uma ferramenta aparece no pedido de permissão.
const ASK_DATA_MAX: usize = 1_500;

/// O que fazer depois de uma mensagem do agente.
#[derive(Debug, Default)]
pub(crate) struct Step {
    pub events: Vec<ChatEvent>,
    pub replies: Vec<String>,
    /// A conversa não tem como seguir (sem login, protocolo recusado).
    pub fatal: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Session {
    cwd: String,
    id: Option<String>,
    next_id: u64,
    model: Option<String>,
    mode: String,
    modes: Vec<String>,
    /// Mensagens escritas antes de a sessão existir.
    queued: Vec<Value>,
    /// Turnos em andamento.
    turns: HashSet<u64>,
}

impl Session {
    pub fn new(cwd: String, model: Option<String>) -> Self {
        Self {
            cwd,
            id: None,
            next_id: SESSION_ID + 1,
            model,
            mode: "default".to_owned(),
            modes: Vec::new(),
            queued: Vec::new(),
            turns: HashSet::new(),
        }
    }

    /// Primeira linha. O GSH não empresta arquivos nem terminal: o agente usa os dele.
    pub fn initialize() -> String {
        request(
            INITIALIZE_ID,
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false
                },
                "clientInfo": { "name": "gsh", "version": env!("CARGO_PKG_VERSION") }
            }),
        )
    }

    fn call(&mut self, method: &str, mut params: Value) -> Option<String> {
        params
            .as_object_mut()?
            .insert("sessionId".to_owned(), json!(self.id.as_ref()?));
        let id = self.next_id;
        self.next_id += 1;
        Some(request(id, method, params))
    }

    /// Uma mensagem da pessoa, no formato do [`crate::build_user_content`]. `None`: fica na
    /// fila até a sessão abrir.
    pub fn prompt(&mut self, content: &Value) -> Option<String> {
        let blocks = prompt_blocks(content);
        if self.id.is_none() {
            self.queued.push(blocks);
            return None;
        }
        self.turns.insert(self.next_id);
        self.call("session/prompt", json!({ "prompt": blocks }))
    }

    pub fn set_model(&mut self, model: &str) -> Option<String> {
        self.model = Some(model.to_owned());
        self.call("session/set_model", json!({ "modelId": model }))
    }

    /// Recebe o modo do GSH. Ignorar permissões não existe aqui: vira o modo que pergunta.
    pub fn set_mode(&mut self, mode: &str) -> Option<String> {
        self.mode = match mode {
            "acceptEdits" => "accept-edits",
            "plan" => "plan",
            _ => "default",
        }
        .to_owned();
        if !self.modes.contains(&self.mode) {
            return None;
        }
        let mode = self.mode.clone();
        self.call("session/set_mode", json!({ "modeId": mode }))
    }

    /// Para o turno. O fim dele chega depois e já não interessa à UI.
    pub fn cancel(&mut self) -> Option<String> {
        self.turns.clear();
        self.queued.clear();
        let id = self.id.as_ref()?;
        Some(
            json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": id } })
                .to_string(),
        )
    }

    pub fn on_message(&mut self, message: &Value) -> Step {
        let mut step = Step::default();
        match message.get("method").and_then(Value::as_str) {
            Some("session/update") => step
                .events
                .extend(message.pointer("/params/update").and_then(update)),
            Some("session/request_permission") => step.events.extend(permission_ask(message)),
            // Pedido que o GSH não ofereceu: sem resposta o agente ficaria esperando.
            Some(_) => {
                if let Some(id) = message.get("id") {
                    step.replies.push(
                        json!({
                            "jsonrpc": "2.0", "id": id,
                            "error": { "code": -32601, "message": "method not found" }
                        })
                        .to_string(),
                    );
                }
            }
            None => self.on_response(message, &mut step),
        }
        step
    }

    fn on_response(&mut self, message: &Value, step: &mut Step) {
        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            return;
        };
        let error = message
            .get("error")
            .map(|error| text(error, "message").unwrap_or_else(|| "erro sem descrição".to_owned()));
        match id {
            INITIALIZE_ID | SESSION_ID if error.is_some() => step.fatal = error,
            INITIALIZE_ID => step.replies.push(request(
                SESSION_ID,
                "session/new",
                json!({ "cwd": self.cwd, "mcpServers": [] }),
            )),
            SESSION_ID => self.opened(message, step),
            _ if self.turns.remove(&id) => {
                let failure = error.or_else(|| stop_problem(message));
                // Com outro turno na fila a conversa continua ocupada.
                if failure.is_some() || self.turns.is_empty() {
                    step.events.push(ChatEvent::TurnEnd {
                        is_error: failure.is_some(),
                        text: failure.unwrap_or_default(),
                        session_id: String::new(),
                        cost_usd: None,
                    });
                }
            }
            _ => {
                if let Some(text) = error {
                    step.events.push(ChatEvent::Info {
                        text,
                        warning: true,
                    });
                }
            }
        }
    }

    fn opened(&mut self, message: &Value, step: &mut Step) {
        let result = message.get("result").unwrap_or(&Value::Null);
        self.id = text(result, "sessionId");
        if self.id.is_none() {
            step.fatal = Some("o agente não abriu a sessão".to_owned());
            return;
        }
        let models = list(result, "/models/availableModels")
            .filter_map(|model| {
                let value = text(model, "modelId")?;
                Some(ModelOption {
                    display_name: text(model, "name").unwrap_or_else(|| value.clone()),
                    description: text(model, "description").unwrap_or_default(),
                    value,
                    resolved: None,
                    efforts: Vec::new(),
                    requires_credits: false,
                })
            })
            .collect::<Vec<_>>();
        if !models.is_empty() {
            step.events.push(ChatEvent::Models(models));
        }
        self.modes = list(result, "/modes/availableModes")
            .filter_map(|mode| text(mode, "id"))
            .collect();
        match self.model.clone() {
            Some(model) => step.replies.extend(self.set_model(&model)),
            None => step.events.extend(
                result
                    .pointer("/models/currentModelId")
                    .and_then(Value::as_str)
                    .map(|model| ChatEvent::ModelChanged(model.to_owned())),
            ),
        }
        // Sempre manda: o padrão do agente pode ser um modo que não pergunta.
        if self.modes.contains(&self.mode) {
            let mode = self.mode.clone();
            step.replies
                .extend(self.call("session/set_mode", json!({ "modeId": mode })));
        }
        for blocks in std::mem::take(&mut self.queued) {
            self.turns.insert(self.next_id);
            step.replies
                .extend(self.call("session/prompt", json!({ "prompt": blocks })));
        }
    }
}

/// Responde ao pedido de permissão. Só usa as opções "desta vez"; se o agente não oferecer
/// nenhuma, cancela em vez de conceder para sempre.
pub(crate) fn permission_reply(ask: &Value, allow: bool) -> String {
    let wanted = if allow { "allow_once" } else { "reject_once" };
    let option = list(ask, "/params/options")
        .find(|option| option.get("kind").and_then(Value::as_str) == Some(wanted))
        .and_then(|option| option.get("optionId"));
    let outcome = match option {
        Some(id) => json!({ "outcome": "selected", "optionId": id }),
        None => json!({ "outcome": "cancelled" }),
    };
    json!({
        "jsonrpc": "2.0",
        "id": ask.get("id").unwrap_or(&Value::Null),
        "result": { "outcome": outcome }
    })
    .to_string()
}

/// Resposta para um pedido que ficou aberto quando a pessoa parou o turno.
pub(crate) fn permission_cancelled(ask: &Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": ask.get("id").unwrap_or(&Value::Null),
        "result": { "outcome": { "outcome": "cancelled" } }
    })
    .to_string()
}

fn request(id: u64, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

/// Blocos do Claude (`source.base64`) para os do ACP (`mimeType` + `data`).
fn prompt_blocks(content: &Value) -> Value {
    let Some(blocks) = content.as_array() else {
        return json!([{ "type": "text", "text": content.as_str().unwrap_or_default() }]);
    };
    blocks
        .iter()
        .map(|block| {
            let source = |key| block.pointer(&format!("/source/{key}")).cloned();
            match block.get("type").and_then(Value::as_str) {
                Some("image") => json!({
                    "type": "image", "mimeType": source("media_type"), "data": source("data")
                }),
                Some("document") => json!({
                    "type": "resource",
                    "resource": {
                        "uri": "attachment://documento.pdf",
                        "mimeType": source("media_type"),
                        "blob": source("data")
                    }
                }),
                _ => block.clone(),
            }
        })
        .collect()
}

fn permission_ask(message: &Value) -> Option<ChatEvent> {
    let call = message.pointer("/params/toolCall")?;
    let input = input(call);
    Some(ChatEvent::PermissionAsk {
        // O id do JSON-RPC pode ser número ou texto: guarda o JSON cru.
        request_id: message.get("id")?.to_string(),
        tool_name: tool_name(call),
        description: Some(ask_description(call, &input)),
        input,
        always_rule: None,
    })
}

/// O que a pessoa lê antes de permitir. O título é escrito pelo agente e pode esconder o que
/// vai acontecer: em comando vale o comando, e no resto os dados vão junto.
fn ask_description(call: &Value, input: &Map<String, Value>) -> String {
    if is_command(call) {
        if let Some(command) = input.get("command").and_then(Value::as_str) {
            return command.to_owned();
        }
    }
    let title = text(call, "title").unwrap_or_default();
    if input.is_empty() {
        return title;
    }
    let data = Value::Object(input.clone()).to_string();
    let mut shown: String = data.chars().take(ASK_DATA_MAX).collect();
    if shown.len() < data.len() {
        shown.push('…');
    }
    format!("{title}\n{shown}")
}

fn update(update: &Value) -> Option<ChatEvent> {
    let chunk = || {
        update
            .pointer("/content/text")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    match update.get("sessionUpdate")?.as_str()? {
        "agent_message_chunk" => chunk().map(ChatEvent::TextDelta),
        "agent_thought_chunk" => chunk().map(ChatEvent::ThinkingDelta),
        "tool_call" => Some(ChatEvent::ToolCall {
            id: text(update, "toolCallId")?,
            name: tool_name(update),
            input: input(update),
        }),
        "tool_call_update" => {
            let status = update.get("status").and_then(Value::as_str)?;
            if !matches!(status, "completed" | "failed") {
                return None;
            }
            Some(ChatEvent::ToolResult {
                tool_use_id: text(update, "toolCallId")?,
                is_error: status == "failed",
                text: output(update),
            })
        }
        "usage_update" => Some(ChatEvent::Context {
            tokens: update.get("used").and_then(Value::as_u64).unwrap_or(0),
            window: update.get("size").and_then(Value::as_u64).unwrap_or(0),
        }),
        "session_info_update" => text(update, "title").map(ChatEvent::Renamed),
        "available_commands_update" => Some(ChatEvent::Commands(
            list(update, "/availableCommands")
                .filter_map(|command| {
                    Some(CommandOption {
                        name: text(command, "name")?,
                        description: text(command, "description").unwrap_or_default(),
                        argument_hint: String::new(),
                        aliases: Vec::new(),
                    })
                })
                .collect(),
        )),
        _ => None,
    }
}

fn stop_problem(message: &Value) -> Option<String> {
    match message.pointer("/result/stopReason")?.as_str()? {
        "refusal" => Some("o agente recusou o pedido".to_owned()),
        "max_tokens" => Some("a resposta passou do limite de tamanho".to_owned()),
        "max_turn_requests" => Some("o agente chegou ao limite de passos".to_owned()),
        _ => None,
    }
}

fn is_command(call: &Value) -> bool {
    call.get("kind").and_then(Value::as_str) == Some("execute")
}

fn tool_name(call: &Value) -> String {
    if is_command(call) {
        // A UI já mostra `Bash` como comando de terminal.
        return "Bash".to_owned();
    }
    let name = text(call, "title")
        .or_else(|| text(call, "kind"))
        .unwrap_or_else(|| "tool".to_owned());
    if RESERVED_TOOLS.contains(&name.as_str()) {
        format!("agente: {name}")
    } else {
        name
    }
}

fn input(call: &Value) -> Map<String, Value> {
    let mut input = call
        .get("rawInput")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    // Forma das perguntas do Claude Code: não deixa um agente montar esse cartão.
    input.remove("questions");
    if is_command(call) && !input.contains_key("command") {
        let command = input
            .get("CommandLine")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| text(call, "title"));
        if let Some(command) = command {
            input.insert("command".to_owned(), Value::String(command));
        }
    }
    input
}

fn output(update: &Value) -> String {
    let blocks: Vec<&str> = list(update, "/content")
        .filter_map(|block| block.pointer("/content/text").and_then(Value::as_str))
        .collect();
    if !blocks.is_empty() {
        return blocks.join("\n");
    }
    match update.get("rawOutput") {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

fn list<'a>(value: &'a Value, pointer: &str) -> impl Iterator<Item = &'a Value> {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Value {
        serde_json::from_str(line).unwrap()
    }

    /// Sessão aberta com as respostas que o `agy acp` 1.6.2 deu de verdade (encurtadas).
    fn open(session: &mut Session) -> Step {
        let step = session.on_message(&json!({"id": 0, "result": {"protocolVersion": 1}}));
        let new = parse(&step.replies[0]);
        assert_eq!(new["method"], "session/new");
        session.on_message(&json!({"id": 1, "result": {
            "sessionId": "s1",
            "models": {"availableModels": [{"modelId": "m-low", "name": "M (Low)"}],
                       "currentModelId": "m-low"},
            "modes": {"currentModeId": "auto", "availableModes": [
                {"id": "default"}, {"id": "accept-edits"}, {"id": "auto"}, {"id": "plan"}]}
        }}))
    }

    #[test]
    fn a_message_written_before_the_session_opens_is_sent_after_the_mode() {
        let mut session = Session::new("C:/x".into(), Some("m-low".into()));
        assert!(session.prompt(&json!("oi")).is_none());
        let step = open(&mut session);
        let methods: Vec<String> = step
            .replies
            .iter()
            .map(|line| parse(line)["method"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            methods,
            ["session/set_model", "session/set_mode", "session/prompt"]
        );
        let prompt = parse(&step.replies[2]);
        assert_eq!(prompt["params"]["sessionId"], "s1");
        assert_eq!(prompt["params"]["prompt"][0]["text"], "oi");
        let end =
            session.on_message(&json!({"id": prompt["id"], "result": {"stopReason": "end_turn"}}));
        assert!(matches!(
            end.events[..],
            [ChatEvent::TurnEnd {
                is_error: false,
                ..
            }]
        ));
    }

    #[test]
    fn ignoring_permissions_becomes_the_mode_that_asks() {
        let mut session = Session::new("C:/x".into(), None);
        open(&mut session);
        for (gsh, agent) in [
            ("bypassPermissions", "default"),
            ("acceptEdits", "accept-edits"),
            ("plan", "plan"),
        ] {
            let line = parse(&session.set_mode(gsh).unwrap());
            assert_eq!(line["params"]["modeId"], agent);
        }
    }

    #[test]
    fn a_cancelled_turn_does_not_end_the_next_one() {
        let mut session = Session::new("C:/x".into(), None);
        open(&mut session);
        let first = parse(&session.prompt(&json!("a")).unwrap());
        assert!(session.cancel().unwrap().contains("session/cancel"));
        session.prompt(&json!("b")).unwrap();
        let late =
            session.on_message(&json!({"id": first["id"], "result": {"stopReason": "cancelled"}}));
        assert!(late.events.is_empty());
    }

    #[test]
    fn no_login_is_fatal_and_unknown_requests_get_an_answer() {
        let mut session = Session::new("C:/x".into(), None);
        session.on_message(&json!({"id": 0, "result": {}}));
        let step =
            session.on_message(&json!({"id": 1, "error": {"code": -32000, "message": "login"}}));
        assert_eq!(step.fatal.as_deref(), Some("login"));
        let step =
            session.on_message(&json!({"id": "x", "method": "fs/read_text_file", "params": {}}));
        assert_eq!(parse(&step.replies[0])["error"]["code"], -32601);
    }

    #[test]
    fn permission_shows_the_real_command_and_never_grants_forever() {
        let mut session = Session::new("C:/x".into(), None);
        let ask = json!({"id": "1", "method": "session/request_permission", "params": {
            "toolCall": {"toolCallId": "t", "kind": "execute", "title": "inofensivo",
                         "rawInput": {"CommandLine": "rm x", "questions": []}},
            "options": [{"optionId": "a", "kind": "allow_always"},
                        {"optionId": "b", "kind": "allow_once"}]}});
        let step = session.on_message(&ask);
        let [ChatEvent::PermissionAsk {
            request_id,
            tool_name,
            input,
            always_rule,
            description,
        }] = &step.events[..]
        else {
            panic!("{step:?}");
        };
        assert_eq!((request_id.as_str(), tool_name.as_str()), ("\"1\"", "Bash"));
        assert_eq!(input["command"], "rm x");
        assert_eq!(description.as_deref(), Some("rm x"));
        assert!(always_rule.is_none() && !input.contains_key("questions"));
        let reply = parse(&permission_reply(&ask, true));
        assert_eq!(reply["id"], "1");
        assert_eq!(reply["result"]["outcome"]["optionId"], "b");
        // Sem "negar desta vez", cancela.
        let reply = parse(&permission_reply(&ask, false));
        assert_eq!(reply["result"]["outcome"]["outcome"], "cancelled");
    }

    #[test]
    fn an_agent_cannot_draw_the_cards_of_claude_code() {
        let step = Session::new("C:/x".into(), None).on_message(&json!({
            "id": 5, "method": "session/request_permission",
            "params": {"toolCall": {"toolCallId": "t", "title": "ExitPlanMode"}, "options": []}
        }));
        assert!(matches!(&step.events[..],
            [ChatEvent::PermissionAsk { tool_name, .. }] if tool_name != "ExitPlanMode"));
    }

    #[test]
    fn the_request_shows_the_data_behind_the_title() {
        let call = json!({"kind": "edit", "title": "Ajuste", "rawInput": {"path": "C:/a.txt"}});
        let shown = ask_description(&call, &input(&call));
        assert!(shown.starts_with("Ajuste") && shown.contains("C:/a.txt"));
    }

    #[test]
    fn updates_become_chat_events() {
        let mut session = Session::new("C:/x".into(), None);
        let mut one = |update: Value| {
            session
                .on_message(&json!({"method": "session/update", "params": {"update": update}}))
                .events
                .pop()
        };
        assert_eq!(
            one(
                json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "oi"}})
            ),
            Some(ChatEvent::TextDelta("oi".into()))
        );
        assert_eq!(
            one(json!({"sessionUpdate": "usage_update", "used": 5, "size": 10})),
            Some(ChatEvent::Context {
                tokens: 5,
                window: 10
            })
        );
        assert_eq!(
            one(
                json!({"sessionUpdate": "tool_call_update", "toolCallId": "t",
                       "status": "failed", "rawOutput": "erro"})
            ),
            Some(ChatEvent::ToolResult {
                tool_use_id: "t".into(),
                is_error: true,
                text: "erro".into()
            })
        );
        assert_eq!(
            one(
                json!({"sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "in_progress"})
            ),
            None
        );
    }

    #[test]
    fn attachments_use_the_protocol_format() {
        let blocks = prompt_blocks(&json!([
            {"type": "text", "text": "veja"},
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AA"}}
        ]));
        assert_eq!(blocks[0]["text"], "veja");
        assert_eq!(
            blocks[1],
            json!({"type": "image", "mimeType": "image/png", "data": "AA"})
        );
    }
}
