//! Descoberta dos executáveis de automação e dos catálogos LSP/modelos.

use gsh_config::schema::HarnessKind;
use std::collections::BTreeMap;
use tokio::process::Command;

#[derive(Debug, Clone, Copy)]
pub struct LanguageDefinition {
    pub id: &'static str,
    pub label: &'static str,
    pub extensions: &'static [&'static str],
    pub command: &'static str,
    pub markers: &'static [&'static str],
}

pub const LANGUAGE_DEFINITIONS: &[LanguageDefinition] = &[
    LanguageDefinition {
        id: "dart",
        label: crate::labels::SETTINGS_LSP_LANG_DART,
        extensions: &["dart"],
        command: "dart language-server --client-id gsh",
        markers: &["pubspec.yaml"],
    },
    LanguageDefinition {
        id: "typescript",
        label: crate::labels::SETTINGS_LSP_LANG_TYPESCRIPT,
        extensions: &["ts", "tsx", "mts", "cts"],
        command: "typescript-language-server --stdio",
        markers: &["tsconfig.json", "package.json"],
    },
    LanguageDefinition {
        id: "javascript",
        label: crate::labels::SETTINGS_LSP_LANG_JAVASCRIPT,
        extensions: &["js", "jsx", "mjs", "cjs"],
        command: "typescript-language-server --stdio",
        markers: &["jsconfig.json", "package.json"],
    },
    LanguageDefinition {
        id: "python",
        label: crate::labels::SETTINGS_LSP_LANG_PYTHON,
        extensions: &["py", "pyi"],
        command: "pyright-langserver --stdio",
        markers: &[
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
            "Pipfile",
        ],
    },
    LanguageDefinition {
        id: "go",
        label: crate::labels::SETTINGS_LSP_LANG_GO,
        extensions: &["go"],
        command: "gopls",
        markers: &["go.mod", "go.work"],
    },
    LanguageDefinition {
        id: "rust",
        label: crate::labels::SETTINGS_LSP_LANG_RUST,
        extensions: &["rs"],
        command: "rust-analyzer",
        markers: &["Cargo.toml"],
    },
    LanguageDefinition {
        id: "php",
        label: crate::labels::SETTINGS_LSP_LANG_PHP,
        extensions: &["php"],
        command: "intelephense --stdio",
        markers: &["composer.json"],
    },
    LanguageDefinition {
        id: "csharp",
        label: crate::labels::SETTINGS_LSP_LANG_CSHARP,
        extensions: &["cs"],
        command: "csharp-ls",
        markers: &["*.csproj", "*.sln"],
    },
    LanguageDefinition {
        id: "java",
        label: crate::labels::SETTINGS_LSP_LANG_JAVA,
        extensions: &["java"],
        command: "jdtls",
        markers: &[
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
        ],
    },
];

pub fn language_definitions() -> &'static [LanguageDefinition] {
    LANGUAGE_DEFINITIONS
}

pub fn language_definition(id: &str) -> Option<&'static LanguageDefinition> {
    LANGUAGE_DEFINITIONS
        .iter()
        .find(|definition| definition.id == id)
}

pub fn harness_from_label(label: &str) -> Option<HarnessKind> {
    match label {
        crate::labels::SETTINGS_HARNESS_ANTIGRAVITY => Some(HarnessKind::Antigravity),
        crate::labels::SETTINGS_HARNESS_CLAUDE_CODE => Some(HarnessKind::ClaudeCode),
        crate::labels::SETTINGS_HARNESS_CODEX => Some(HarnessKind::Codex),
        crate::labels::SETTINGS_HARNESS_CURSOR => Some(HarnessKind::Cursor),
        crate::labels::SETTINGS_HARNESS_GITHUB_COPILOT => Some(HarnessKind::GitHubCopilot),
        crate::labels::SETTINGS_HARNESS_OPENCODE => Some(HarnessKind::OpenCode),
        crate::labels::SETTINGS_HARNESS_PI => Some(HarnessKind::Pi),
        _ => None,
    }
}

pub async fn probe_language_servers(commands: BTreeMap<String, String>) -> Vec<(String, bool)> {
    let mut results = Vec::with_capacity(LANGUAGE_DEFINITIONS.len());
    for definition in LANGUAGE_DEFINITIONS {
        let command = commands
            .get(definition.id)
            .map_or(definition.command, String::as_str);
        let available = gsh_editor::lsp::probe_command(command).await;
        results.push((definition.id.to_owned(), available));
    }
    results
}

const HARNESSES: &[(HarnessKind, &str, &[&str])] = &[
    (HarnessKind::Antigravity, "agy", &["antigravity"]),
    (HarnessKind::ClaudeCode, "claude", &["claude-code"]),
    (HarnessKind::Codex, "codex", &[]),
    (HarnessKind::Cursor, "cursor-agent", &["cursor", "agent"]),
    (HarnessKind::GitHubCopilot, "copilot", &["github-copilot"]),
    (HarnessKind::OpenCode, "opencode", &[]),
    (HarnessKind::Pi, "pi", &[]),
];

pub(super) fn executable(kind: HarnessKind) -> Option<std::path::PathBuf> {
    let (_, primary, aliases) = harnesses_entry(kind)?;
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    std::iter::once(*primary)
        .chain(aliases.iter().copied())
        .map(gsh_chat::resolve_executable)
        .chain(home.into_iter().flat_map(|home| {
            let candidate = match kind {
                HarnessKind::Antigravity => Some("agy"),
                HarnessKind::Cursor => Some("cursor-agent"),
                HarnessKind::GitHubCopilot => Some("copilot"),
                HarnessKind::Pi => Some("pi"),
                _ => None,
            };
            candidate
                .into_iter()
                .map(move |name| home.join(".local/bin").join(name))
        }))
        .find(|path| path.is_file())
}

fn harnesses_entry(
    kind: HarnessKind,
) -> Option<&'static (HarnessKind, &'static str, &'static [&'static str])> {
    HARNESSES
        .iter()
        .find(|(candidate, _, _)| *candidate == kind)
}

pub async fn discover_harnesses() -> Vec<HarnessKind> {
    HARNESSES
        .iter()
        .filter_map(|(kind, _, _)| executable(*kind).map(|_| *kind))
        .collect()
}

pub async fn discover_models(harness: Option<HarnessKind>) -> Vec<String> {
    let Some(harness) = harness else {
        return Vec::new();
    };
    if harness == HarnessKind::GitHubCopilot {
        return vec![String::from("auto")];
    }
    if harness == HarnessKind::ClaudeCode {
        return Vec::new();
    }
    let Some(executable) = executable(harness) else {
        return Vec::new();
    };
    let args: &[&str] = match harness {
        HarnessKind::Pi => &[
            "--no-session",
            "--no-tools",
            "--no-skills",
            "--no-context-files",
            "--no-approve",
            "--list-models",
        ],
        HarnessKind::Codex => return discover_codex_models(&executable).await,
        HarnessKind::OpenCode => &["models"],
        HarnessKind::Cursor => &["models"],
        HarnessKind::Antigravity => &["models"],
        HarnessKind::ClaudeCode | HarnessKind::GitHubCopilot => &[],
    };
    let output = run_output(&executable, args).await;
    let Some(output) = output else {
        return Vec::new();
    };
    match harness {
        HarnessKind::Pi => parse_pi_models(&output),
        HarnessKind::OpenCode => parse_opencode_models(&output),
        HarnessKind::Cursor => parse_cursor_models(&output),
        HarnessKind::Antigravity => parse_antigravity_models(&output),
        _ => Vec::new(),
    }
}

async fn run_output(executable: &std::path::Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new(executable);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
        .args(args)
        .envs(gsh_chat::env_with_dir_on_path(executable, &[]))
        .kill_on_drop(true);
    let result = tokio::time::timeout(std::time::Duration::from_secs(20), command.output())
        .await
        .ok()?
        .ok()?;
    result
        .status
        .success()
        .then(|| String::from_utf8_lossy(&result.stdout).into_owned())
}

fn unique(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut result = Vec::new();
    for value in values {
        if !value.is_empty() && !result.contains(&value) {
            result.push(value);
        }
    }
    result
}

pub fn parse_pi_models(output: &str) -> Vec<String> {
    unique(output.lines().skip(1).filter_map(|line| {
        let columns = split_columns(line);
        Some(format!("{}/{}", columns.first()?, columns.get(1)?))
    }))
}

pub fn parse_opencode_models(output: &str) -> Vec<String> {
    unique(
        output
            .lines()
            .map(str::trim)
            .filter(|line| {
                line.split_once('/')
                    .is_some_and(|(provider, model)| !provider.is_empty() && !model.is_empty())
            })
            .map(str::to_owned),
    )
}

pub fn parse_cursor_models(output: &str) -> Vec<String> {
    unique(output.lines().filter_map(|line| {
        line.trim()
            .split_once(" - ")
            .map(|(id, _)| id.trim().to_owned())
    }))
}

pub fn parse_antigravity_models(output: &str) -> Vec<String> {
    unique(output.lines().filter_map(|line| {
        let columns = split_columns(line);
        let id = columns.first()?.trim();
        let label = columns.get(1)?.trim();
        (!id.is_empty() && !id.contains(' ') && !label.is_empty()).then(|| id.to_owned())
    }))
}

fn split_columns(line: &str) -> Vec<&str> {
    let mut columns = Vec::new();
    let mut start = 0;
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
            let separator_start = index;
            while index < bytes.len() && bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
                index += 1;
            }
            let separator = bytes
                .get(separator_start..index)
                .is_some_and(|value| value.contains(&b'\t'));
            if index - separator_start >= 2 || separator {
                let column = line.get(start..separator_start).map_or("", str::trim);
                if !column.is_empty() {
                    columns.push(column);
                }
                start = index;
            }
        } else {
            index += 1;
        }
    }
    let last = line.get(start..).map_or("", str::trim);
    if !last.is_empty() {
        columns.push(last);
    }
    columns
}

async fn discover_codex_models(executable: &std::path::Path) -> Vec<String> {
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let mut command = Command::new(executable);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let Ok(mut child) = command
        .arg("app-server")
        .envs(gsh_chat::env_with_dir_on_path(executable, &[]))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return Vec::new();
    };
    let Some(mut input) = child.stdin.take() else {
        return Vec::new();
    };
    let Some(output) = child.stdout.take() else {
        return Vec::new();
    };
    let mut lines = BufReader::new(output).lines();
    let initialize = serde_json::json!({"method":"initialize","id":1,"params":{"clientInfo":{"name":"GSH","version":"1"}}});
    if input
        .write_all(format!("{initialize}\n").as_bytes())
        .await
        .is_err()
    {
        return Vec::new();
    }
    let result = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            if value.get("id").and_then(serde_json::Value::as_i64) == Some(1) {
                let _ = input.write_all(b"{\"method\":\"initialized\"}\n{\"method\":\"model/list\",\"id\":2,\"params\":{\"limit\":100,\"includeHidden\":false}}\n").await;
            } else if value.get("id").and_then(serde_json::Value::as_i64) == Some(2) {
                return parse_codex_model_response(&value);
            }
        }
        Vec::new()
    }).await;
    let _ = child.kill().await;
    result.unwrap_or_default()
}

fn parse_codex_model_response(value: &serde_json::Value) -> Vec<String> {
    value
        .pointer("/result/data")
        .or_else(|| value.pointer("/result/models"))
        .and_then(serde_json::Value::as_array)
        .map_or_else(Vec::new, |models| {
            unique(models.iter().filter_map(|model| {
                model
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            }))
        })
}

#[cfg(test)]
mod tests {
    use super::{
        harness_from_label, parse_antigravity_models, parse_codex_model_response,
        parse_cursor_models, parse_opencode_models, parse_pi_models,
    };
    use gsh_config::schema::HarnessKind;

    #[test]
    fn model_catalog_parsers_keep_ids_and_remove_duplicates() {
        assert_eq!(
            parse_pi_models("Provider  Model\nopenai  gpt-5\nopenai  gpt-5\n"),
            vec!["openai/gpt-5"]
        );
        assert_eq!(
            parse_opencode_models("openai/gpt-5\ninvalid\n"),
            vec!["openai/gpt-5"]
        );
        assert_eq!(
            parse_cursor_models("Available models\nauto - Auto (default)"),
            vec!["auto"]
        );
        assert_eq!(
            parse_antigravity_models(
                "Fetching available models...\nclaude-opus  Claude Opus\nmodel1  Model One"
            ),
            vec!["claude-opus", "model1"]
        );
    }

    #[test]
    fn codex_model_response_accepts_protocol_catalog_shapes() {
        let data = serde_json::json!({"result":{"data":[{"id":"gpt-5"},{"id":"gpt-5"}]}});
        let models = serde_json::json!({"result":{"models":[{"id":"gpt-5-codex"}]}});
        assert_eq!(parse_codex_model_response(&data), vec!["gpt-5"]);
        assert_eq!(parse_codex_model_response(&models), vec!["gpt-5-codex"]);
    }

    #[test]
    fn harness_selection_keeps_known_names_and_treats_other_labels_as_disabled() {
        assert_eq!(
            harness_from_label("Claude Code"),
            Some(HarnessKind::ClaudeCode)
        );
        assert_eq!(
            harness_from_label("GitHub Copilot"),
            Some(HarnessKind::GitHubCopilot)
        );
        assert_eq!(harness_from_label("Desativado"), None);
        assert_eq!(harness_from_label("Disabled"), None);
    }
}
