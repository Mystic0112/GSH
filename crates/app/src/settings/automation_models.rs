//! Catálogo de modelos do harness, descoberto pela CLI instalada.

pub fn parse_pi_models(output: &str) -> Vec<String> {
    let mut models = Vec::new();
    for line in output.lines().skip(1) {
        let mut columns = line.trim().split_whitespace();
        let Some(provider) = columns.next() else { continue };
        let Some(model) = columns.next() else { continue };
        let id = format!("{provider}/{model}");
        if !models.contains(&id) { models.push(id); }
    }
    models
}

pub async fn discover_models(harness: Option<gsh_config::schema::HarnessKind>) -> Vec<String> {
    if harness != Some(gsh_config::schema::HarnessKind::Pi) { return Vec::new(); }
    let executable = gsh_chat::resolve_executable("pi");
    let mut command = tokio::process::Command::new(&executable);
    command.args(["--no-session", "--no-tools", "--no-skills", "--no-context-files", "--no-approve", "--list-models"])
        .envs(gsh_chat::env_with_dir_on_path(&executable, &[]))
        .kill_on_drop(true);
    let result = command.output();
    match tokio::time::timeout(std::time::Duration::from_secs(20), result).await {
        Ok(Ok(output)) if output.status.success() => parse_pi_models(&String::from_utf8_lossy(&output.stdout)),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_pi_models;

    #[test]
    fn parses_and_deduplicates_the_pi_cli_catalog() {
        assert_eq!(parse_pi_models("Provider  Model\nopenai  gpt-5\nopenai  gpt-5\n"), vec![String::from("openai/gpt-5")]);
    }
}
