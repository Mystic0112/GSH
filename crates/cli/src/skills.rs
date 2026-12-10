//! Instalação idempotente das skills GSH nos diretórios dos harnesses.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::CliError;

include!(concat!(env!("OUT_DIR"), "/skills_gen.rs"));

const MANIFEST: &str = ".gsh-skill.json";
const AGENTS: &[(&str, &str, &str)] = &[
    ("claude", ".claude/skills", ".claude"),
    ("codex", ".codex/skills", ".codex"),
    ("pi", ".pi/agent/skills", ".pi/agent"),
    (
        "antigravity",
        ".gemini/antigravity-cli/skills",
        ".gemini/antigravity-cli",
    ),
];

pub fn install(args: &[String]) -> Result<String, CliError> {
    let mut agent = "all";
    let mut force = false;
    let mut list = false;
    let mut i = 0;
    while let Some(arg) = args.get(i).map(String::as_str) {
        match arg {
            "--agent" => {
                i += 1;
                agent = args.get(i).map(String::as_str).ok_or_else(|| {
                    CliError::usage("gsh install-skill: --agent requires a value")
                })?;
            }
            "--force" | "-f" => force = true,
            "--list" => list = true,
            "-h" | "--help" => return Ok(
                "gsh install-skill [--agent claude|codex|pi|antigravity|all] [--force] [--list]\n"
                    .into(),
            ),
            _ if arg.starts_with("--agent=") => {
                agent = arg.get("--agent=".len()..).unwrap_or_default()
            }
            _ => {
                return Err(CliError::usage(format!(
                    "gsh install-skill: unknown flag {arg}"
                )))
            }
        }
        i += 1;
    }
    if list {
        let names = skill_names();
        let mut rows = Vec::new();
        for name in names {
            rows.push(name.clone());
            for (path, bytes) in SKILLS
                .iter()
                .filter(|(path, _)| path.starts_with(&format!("{name}/")))
            {
                rows.push(format!("  {path} ({} bytes)", bytes.len()));
            }
        }
        return Ok(format!("{}\n", rows.join("\n")));
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| CliError::App("HOME not resolved".into()))?;
    let targets = AGENTS
        .iter()
        .filter(|(name, _, _)| agent == "all" || agent == *name)
        .collect::<Vec<_>>();
    if targets.is_empty() {
        return Err(CliError::usage(format!(
            "gsh install-skill: unknown agent {agent} (claude|codex|pi|antigravity|all)"
        )));
    }
    let mut reports = Vec::new();
    for (name, skills_dir, marker) in targets {
        if agent == "all" && !home.join(marker).exists() {
            continue;
        }
        let root = home.join(skills_dir);
        let report = install_tree(&root, SKILLS, force)
            .map_err(|error| CliError::App(format!("{name}: {error}")))?;
        let status = if report.0 == 0 && report.1 == 0 {
            "skills already installed".to_owned()
        } else {
            format!(
                "{} file(s) written, {} removed, {} unchanged",
                report.0, report.1, report.2
            )
        };
        reports.push(format!("gsh: {name}: {status} ({})", root.display()));
    }
    if reports.is_empty() {
        reports.push(format!(
            "gsh: no agent skills folder found in {} (nothing installed)",
            home.display()
        ));
    }
    Ok(format!("{}\n", reports.join("\n")))
}

pub fn template(name: &str) -> Option<&'static [u8]> {
    let key = format!("gsh-design/templates/{name}.panel");
    SKILLS
        .iter()
        .find(|(path, _)| *path == key)
        .map(|(_, bytes)| *bytes)
}

fn skill_names() -> Vec<String> {
    let mut names = BTreeSet::new();
    for (path, _) in SKILLS {
        if let Some((name, _)) = path.split_once('/') {
            names.insert(name.to_owned());
        }
    }
    names.into_iter().collect()
}

fn install_tree(
    root: &Path,
    skills: &[(&str, &[u8])],
    force: bool,
) -> std::io::Result<(usize, usize, usize)> {
    let mut written = 0;
    let mut removed = 0;
    let mut unchanged = 0;
    let names = skills
        .iter()
        .filter_map(|(path, _)| path.split_once('/').map(|(name, _)| name))
        .collect::<BTreeSet<_>>();
    for name in names {
        let dir = root.join(name);
        fs::create_dir_all(&dir)?;
        let manifest = dir.join(MANIFEST);
        let previous = fs::read_to_string(&manifest)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .unwrap_or_default()
            .into_iter()
            .collect::<BTreeSet<_>>();
        let mut current = BTreeSet::new();
        for (path, bytes) in skills
            .iter()
            .filter(|(path, _)| path.starts_with(&format!("{name}/")))
        {
            let Some(relative) = path
                .strip_prefix(name)
                .and_then(|path| path.strip_prefix('/'))
            else {
                continue;
            };
            current.insert(relative.to_owned());
            let target = dir.join(relative);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            if !force && fs::read(&target).is_ok_and(|existing| existing == *bytes) {
                unchanged += 1;
            } else {
                fs::write(&target, bytes)?;
                written += 1;
            }
        }
        for stale in previous.difference(&current) {
            if Path::new(stale)
                .components()
                .any(|component| !matches!(component, std::path::Component::Normal(_)))
            {
                continue;
            }
            let target = dir.join(stale);
            if target.is_file() {
                fs::remove_file(&target)?;
                removed += 1;
            }
        }
        let manifest_data = serde_json::to_vec(&current.into_iter().collect::<Vec<_>>())
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        fs::write(manifest, manifest_data)?;
    }
    Ok((written, removed, unchanged))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_only_manifest_owned_files_and_is_idempotent() {
        let root = std::env::temp_dir().join(format!("gsh-skills-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let first = install_tree(&root, &[("gsh-cli/SKILL.md", b"skill")], false).unwrap();
        assert_eq!(first, (1, 0, 0));
        fs::write(root.join("gsh-cli/user.md"), b"user").unwrap();
        let second = install_tree(&root, &[("gsh-cli/SKILL.md", b"skill")], false).unwrap();
        assert_eq!(second, (0, 0, 1));
        assert!(root.join("gsh-cli/user.md").exists());
        let _ = fs::remove_dir_all(root);
    }
}
