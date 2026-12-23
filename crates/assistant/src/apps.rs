//! Aplicativos que a voz pode abrir: só o que já está no menu Iniciar, mais alguns do Windows.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::AssistantError;
use crate::intent::normalize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub target: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Match {
    /// Nome exato de um app comum: abre direto.
    Exact(App),
    /// Nome parecido, ou app que mexe no sistema: pergunta antes.
    Ask(App),
    None,
}

const BUILTIN: &[(&str, &str)] = &[
    ("Calculadora", "calc.exe"),
    ("Bloco de notas", "notepad.exe"),
    ("Explorador de arquivos", "explorer.exe"),
    ("Paint", "mspaint.exe"),
];

/// Programas que dão poder sobre o sistema: nunca abrem sem aprovação.
const SENSITIVE: &[&str] = &[
    "powershell",
    "terminal",
    "prompt de comando",
    "command prompt",
    "cmd",
    "git bash",
    "registro",
    "regedit",
    "registry",
    "servicos",
    "services",
    "gerenciamento",
    "management",
    "executar",
    "run",
];

fn sensitive(name: &str) -> bool {
    let padded = format!(" {name} ");
    SENSITIVE
        .iter()
        .any(|word| padded.contains(&format!(" {word} ")))
}

fn scan(dir: &Path, depth: u8, out: &mut Vec<App>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.is_dir() {
            if depth > 0 {
                scan(&path, depth - 1, out);
            }
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        {
            let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            let plain = normalize(name);
            if !plain.contains("uninstall") && !plain.contains("desinstal") {
                out.push(App {
                    name: name.to_owned(),
                    target: path.clone(),
                });
            }
        }
    }
}

/// Lista os aplicativos do menu Iniciar (vazia fora do Windows).
pub fn installed() -> Vec<App> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let mut apps: Vec<App> = BUILTIN
        .iter()
        .map(|(name, target)| App {
            name: (*name).to_owned(),
            target: PathBuf::from(target),
        })
        .collect();
    for base in ["APPDATA", "ProgramData"] {
        if let Some(base) = std::env::var_os(base) {
            scan(
                &PathBuf::from(base).join("Microsoft/Windows/Start Menu/Programs"),
                3,
                &mut apps,
            );
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    apps.retain(|app| seen.insert(normalize(&app.name)));
    apps
}

pub fn find(apps: &[App], wanted: &str) -> Match {
    let wanted = normalize(wanted);
    if wanted.is_empty() {
        return Match::None;
    }
    if let Some(app) = apps.iter().find(|app| normalize(&app.name) == wanted) {
        return if sensitive(&wanted) {
            Match::Ask(app.clone())
        } else {
            Match::Exact(app.clone())
        };
    }
    let mut near: Vec<&App> = apps
        .iter()
        .filter(|app| format!(" {} ", normalize(&app.name)).contains(&format!(" {wanted} ")))
        .collect();
    near.sort_by_key(|app| app.name.len());
    near.first()
        .map_or(Match::None, |app| Match::Ask((*app).clone()))
}

pub fn open(app: &App) -> Result<(), AssistantError> {
    // O caminho vem da lista acima, nunca da fala. O Explorer resolve o atalho e não herda
    // console.
    let mut command = if app.target.extension().is_some_and(|ext| ext == "lnk") {
        let mut command = Command::new("explorer.exe");
        command.arg(&app.target);
        command
    } else {
        Command::new(&app.target)
    };
    command
        .spawn()
        .map(drop)
        .map_err(|error| AssistantError::OpenApp(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> App {
        App {
            name: name.into(),
            target: PathBuf::from(format!("{name}.lnk")),
        }
    }

    #[test]
    fn exact_name_opens_and_near_name_asks() {
        let apps = [
            app("Spotify"),
            app("Google Chrome"),
            app("Windows PowerShell"),
        ];
        assert_eq!(find(&apps, "spotify"), Match::Exact(app("Spotify")));
        assert_eq!(find(&apps, "chrome"), Match::Ask(app("Google Chrome")));
        assert_eq!(find(&apps, "banco"), Match::None);
        assert_eq!(find(&apps, ""), Match::None);
    }

    #[test]
    fn system_tools_always_ask() {
        for name in [
            "Windows PowerShell",
            "Terminal",
            "Prompt de Comando",
            "Editor do Registro",
        ] {
            assert_eq!(find(&[app(name)], name), Match::Ask(app(name)), "{name}");
        }
    }
}
