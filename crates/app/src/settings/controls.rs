//! Validação por seção e alteração pontual do TOML existente.
use super::{Error, Section, Settings};
use gsh_config::schema::FarmTeam;
use std::path::Path;

pub fn save(path: &Path, settings: &Settings) -> Result<gsh_config::Config, Error> {
    let _ = gsh_config::load(path).map_err(Error::Config)?;
    let original = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(error)),
    };
    let mut doc = gsh_core::strip_bom(&original)
        .parse::<toml_edit::DocumentMut>()
        .map_err(Error::Document)?;
    match settings.section {
        Section::Team => return save_team(path, &settings.current.farm.team),
        Section::Appearance => {
            let size = number(
                &settings.interface_size,
                11.0,
                22.0,
                Error::InvalidInterfaceSize,
            )?;
            doc.as_table_mut()
                .insert("interfaceSize", toml_edit::value(size));
            let chat = table(&mut doc, "chat")?;
            chat.insert(
                "transcriptWidth",
                toml_edit::value(settings.transcript_width.name()),
            );
            if let Ok(mode) = super::appearance::parse_theme(settings.theme_mode.name()) {
                doc.as_table_mut()
                    .insert("themeMode", toml_edit::value(mode.name()));
            }
            doc.as_table_mut().insert(
                "swapSidePanels",
                toml_edit::value(settings.current.swap_side_panels),
            );
            doc.as_table_mut().insert(
                "pinUserMessage",
                toml_edit::value(settings.current.pin_user_message),
            );
            doc.as_table_mut()
                .insert("codeSize", toml_edit::value(settings.current.code_size));
            if let Some(font) = settings.current.interface_font.as_deref() {
                doc.as_table_mut()
                    .insert("interfaceFont", toml_edit::value(font));
            } else {
                doc.remove("interfaceFont");
            }
            if let Some(font) = settings.current.code_font.as_deref() {
                doc.as_table_mut()
                    .insert("codeFont", toml_edit::value(font));
            } else {
                doc.remove("codeFont");
            }
            if let Some(font) = settings.current.terminal_font.as_deref() {
                doc.as_table_mut()
                    .insert("terminalFont", toml_edit::value(font));
            } else {
                doc.remove("terminalFont");
            }
            if let Some(size) = settings.current.terminal_size {
                doc.as_table_mut()
                    .insert("terminalSize", toml_edit::value(size));
            } else {
                doc.remove("terminalSize");
            }
            doc.as_table_mut().insert(
                "terminalFontWeight",
                toml_edit::value(settings.current.terminal_font_weight.name()),
            );
        }
        Section::Terminal => {
            let shell = settings.shell.trim();
            if shell.is_empty() || shell.contains('\0') {
                return Err(Error::InvalidShell);
            }
            let scrollback = settings
                .scrollback
                .trim()
                .parse::<i64>()
                .map_err(|_| Error::InvalidScrollback)?;
            if !(1000..=100_000).contains(&scrollback) {
                return Err(Error::InvalidScrollback);
            }
            let size = number(
                &settings.terminal_size,
                8.0,
                32.0,
                Error::InvalidTerminalSize,
            )?;
            let table = table(&mut doc, "terminal")?;
            table.insert("shell", toml_edit::value(shell));
            table.insert("scrollback", toml_edit::value(scrollback));
            doc.as_table_mut()
                .insert("terminalSize", toml_edit::value(size));
            doc.as_table_mut().insert(
                "closeTabOnShellExit",
                toml_edit::value(settings.current.close_tab_on_shell_exit),
            );
        }
        Section::Editor => {
            let tab = settings
                .tab_size
                .trim()
                .parse::<i64>()
                .map_err(|_| Error::InvalidTabSize)?;
            if tab != 2 && tab != 4 {
                return Err(Error::InvalidTabSize);
            }
            let table = table(&mut doc, "editor")?;
            table.insert("tabSize", toml_edit::value(tab));
            table.insert("syntaxHighlight", toml_edit::value(settings.highlight));
            table.insert("wordWrap", toml_edit::value(settings.wrap));
        }
        Section::Notifications => {
            doc.as_table_mut().insert(
                "notificationsEnabled",
                toml_edit::value(settings.notifications),
            );
            let sound = table(&mut doc, "sound")?;
            if !sound.contains_key("events") {
                sound.insert("events", toml_edit::Item::Table(toml_edit::Table::new()));
            }
            let events = sound
                .get_mut("events")
                .and_then(toml_edit::Item::as_table_like_mut)
                .ok_or(Error::InvalidSection)?;
            events.insert(
                "actionRequired",
                toml_edit::value(settings.permission_sound),
            );
            for (event, enabled) in &settings.current.sound.events {
                events.insert(event.name(), toml_edit::value(*enabled));
            }
            sound.insert(
                "volume",
                toml_edit::value(settings.current.sound.volume.clamp(0.0, 100.0)),
            );
            let active = sound
                .entry("onActiveTab")
                .or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
            if let Some(map) = active.as_table_like_mut() {
                for (event, enabled) in &settings.current.sound.on_active_tab {
                    map.insert(event.name(), toml_edit::value(*enabled));
                }
            }
            let files = sound
                .entry("files")
                .or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
            if let Some(map) = files.as_table_like_mut() {
                map.remove("turnDone");
                map.remove("actionRequired");
                for (event, path) in &settings.current.sound.files {
                    map.insert(event.name(), toml_edit::value(path.as_str()));
                }
            }
        }
        Section::Automations => {
            let automation = table(&mut doc, "automation")?;
            if let Some(harness) = settings.current.automation.harness_id {
                automation.insert("harnessId", toml_edit::value(harness.name()));
            } else {
                automation.remove("harnessId");
            }
            if let Some(model) = settings.current.automation.model() {
                automation.insert("modelId", toml_edit::value(model));
            } else {
                automation.remove("modelId");
            }
        }
        Section::LanguageServers => {
            doc.as_table_mut().insert(
                "formatOnSave",
                toml_edit::value(settings.current.format_on_save),
            );
            for (key, values) in [
                ("lspCommands", &settings.current.lsp_commands),
                ("lspFormatters", &settings.current.lsp_formatters),
            ] {
                let target = table(&mut doc, key)?;
                let old = target
                    .iter()
                    .map(|(key, _)| key.to_owned())
                    .collect::<Vec<_>>();
                for key in old {
                    target.remove(&key);
                }
                for (language, command) in values {
                    target.insert(language, toml_edit::value(command));
                }
            }
        }
        Section::Features => {
            let mut hidden = toml_edit::Array::new();
            for feature in &settings.current.features.hidden {
                hidden.push(feature.name());
            }
            table(&mut doc, "features")?.insert("hidden", toml_edit::value(hidden));
            table(&mut doc, "farm")?.insert(
                "scenery",
                toml_edit::value(settings.current.farm.scenery.name()),
            );
        }
        Section::General => {
            doc.as_table_mut()
                .insert("showGsh", toml_edit::value(settings.current.show_gsh));
            doc.as_table_mut().insert(
                "updateCheckFrequency",
                toml_edit::value(settings.current.update_check_frequency.name()),
            );
            table(&mut doc, "editor")?.insert(
                "engine",
                toml_edit::value(settings.current.editor.engine.name()),
            );
        }
        Section::Shortcuts => {
            let shortcuts = table(&mut doc, "shortcuts")?;
            let old = crate::app_menu_model::ENTRIES
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>();
            for key in old {
                shortcuts.remove(key);
            }
            for (id, binding) in &settings.current.shortcuts {
                if !crate::app_menu_model::ENTRIES
                    .iter()
                    .any(|entry| entry.id == id)
                {
                    continue;
                }
                if !crate::app_menu_model::valid_binding(binding) {
                    return Err(Error::InvalidSection);
                }
                shortcuts.insert(id, toml_edit::value(binding));
            }
        }
        Section::RemoteHosts => {
            let mut hosts = toml_edit::ArrayOfTables::new();
            for host in &settings.current.remote_hosts {
                let mut entry = toml_edit::Table::new();
                entry.insert("id", toml_edit::value(host.id.as_str()));
                entry.insert("name", toml_edit::value(host.name.as_str()));
                entry.insert("ssh", toml_edit::value(host.ssh_target.as_str()));
                entry.insert("port", toml_edit::value(i64::from(host.port)));
                entry.insert(
                    "auth",
                    toml_edit::value(match host.auth {
                        gsh_config::schema::RemoteHostAuth::Key => "key",
                        gsh_config::schema::RemoteHostAuth::Password => "password",
                    }),
                );
                if let Some(identity) = host.identity_file.as_deref() {
                    entry.insert("identity", toml_edit::value(identity));
                }
                hosts.push(entry);
            }
            doc.as_table_mut()
                .insert("remoteHosts", toml_edit::Item::ArrayOfTables(hosts));
        }
        Section::LocalSend => return save_localsend(path, &settings.current.localsend),
    }
    let contents = doc.to_string();
    let config = gsh_config::load::parse(path, &contents).map_err(Error::Config)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    super::write_atomic(path, &contents)?;
    Ok(config)
}

pub fn save_farm_scenery(
    path: &Path,
    scenery: gsh_config::schema::FarmScenery,
) -> Result<gsh_config::Config, Error> {
    let _ = gsh_config::load(path).map_err(Error::Config)?;
    let original = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(error)),
    };
    let mut doc = gsh_core::strip_bom(&original)
        .parse::<toml_edit::DocumentMut>()
        .map_err(Error::Document)?;
    table(&mut doc, "farm")?.insert("scenery", toml_edit::value(scenery.name()));
    let contents = doc.to_string();
    let config = gsh_config::load::parse(path, &contents).map_err(Error::Config)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    super::write_atomic(path, &contents)?;
    Ok(config)
}

pub fn save_farm_plots(
    path: &Path,
    plots: &std::collections::BTreeMap<String, usize>,
) -> Result<gsh_config::Config, Error> {
    if plots.iter().any(|(project, slot)| {
        project.trim().is_empty()
            || project.len() > 4096
            || project.chars().any(char::is_control)
            || *slot >= 4096
    }) {
        return Err(Error::InvalidSection);
    }
    let _ = gsh_config::load(path).map_err(Error::Config)?;
    let original = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(error)),
    };
    let mut doc = gsh_core::strip_bom(&original)
        .parse::<toml_edit::DocumentMut>()
        .map_err(Error::Document)?;
    let farm = table(&mut doc, "farm")?;
    let mut saved = toml_edit::Table::new();
    for (project, slot) in plots {
        saved.insert(project, toml_edit::value(*slot as i64));
    }
    farm.insert("plots", toml_edit::Item::Table(saved));
    let contents = doc.to_string();
    let config = gsh_config::load::parse(path, &contents).map_err(Error::Config)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    super::write_atomic(path, &contents)?;
    Ok(config)
}

pub fn save_chat_preference(
    path: &Path,
    key: &str,
    value: &str,
) -> Result<gsh_config::Config, Error> {
    let field = match key {
        "permissionMode"
            if matches!(
                value,
                "default" | "acceptEdits" | "plan" | "bypassPermissions"
            ) =>
        {
            key
        }
        "effort"
            if !value.is_empty() && value.len() <= 128 && !value.chars().any(char::is_control) =>
        {
            key
        }
        _ => return Err(Error::InvalidSection),
    };
    let _ = gsh_config::load(path).map_err(Error::Config)?;
    let original = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(error)),
    };
    let mut doc = gsh_core::strip_bom(&original)
        .parse::<toml_edit::DocumentMut>()
        .map_err(Error::Document)?;
    table(&mut doc, "chat")?.insert(field, toml_edit::value(value));
    let contents = doc.to_string();
    let config = gsh_config::load::parse(path, &contents).map_err(Error::Config)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    super::write_atomic(path, &contents)?;
    Ok(config)
}
fn number(value: &str, min: f64, max: f64, error: Error) -> Result<f64, Error> {
    match value.trim().parse::<f64>() {
        Ok(value) if value.is_finite() && (min..=max).contains(&value) => Ok(value),
        _ => Err(error),
    }
}
pub(super) fn table<'a>(
    doc: &'a mut toml_edit::DocumentMut,
    key: &str,
) -> Result<&'a mut dyn toml_edit::TableLike, Error> {
    if !doc.contains_key(key) {
        doc.as_table_mut()
            .insert(key, toml_edit::Item::Table(toml_edit::Table::new()));
    }
    doc.get_mut(key)
        .and_then(toml_edit::Item::as_table_like_mut)
        .ok_or(Error::InvalidSection)
}

/// Persiste os campos de `[farm.team]`, preservando o restante do TOML como o Flutter faz ao
/// atualizar uma preferência isolada.
pub fn save_team(path: &Path, team: &FarmTeam) -> Result<gsh_config::Config, Error> {
    let _ = gsh_config::load(path).map_err(Error::Config)?;
    let original = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(error)),
    };
    let mut doc = gsh_core::strip_bom(&original)
        .parse::<toml_edit::DocumentMut>()
        .map_err(Error::Document)?;
    let farm = table(&mut doc, "farm")?;
    if !farm.contains_key("team") {
        farm.insert("team", toml_edit::Item::Table(toml_edit::Table::new()));
    }
    let team_table = farm
        .get_mut("team")
        .and_then(toml_edit::Item::as_table_like_mut)
        .ok_or(Error::InvalidSection)?;
    team_table.insert("enabled", toml_edit::value(team.enabled));
    team_table.insert("name", toml_edit::value(team.name.trim()));
    team_table.insert("me", toml_edit::value(team.me.trim()));
    team_table.insert("showTitles", toml_edit::value(team.show_titles));
    team_table.insert("network", toml_edit::value(team.network.trim()));
    team_table.insert("doorAsk", toml_edit::value(team.door_ask));
    team_table.insert("doorAllow", toml_edit::value(team.door_allow.trim()));
    if team.secret.is_empty() {
        team_table.remove("secret");
    } else {
        team_table.insert("secret", toml_edit::value(&team.secret));
    }
    let contents = doc.to_string();
    let config = gsh_config::load::parse(path, &contents).map_err(Error::Config)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    super::write_atomic(path, &contents)?;
    Ok(config)
}

pub fn save_localsend(
    path: &Path,
    localsend: &gsh_config::schema::LocalSend,
) -> Result<gsh_config::Config, Error> {
    let _ = gsh_config::load(path).map_err(Error::Config)?;
    let original = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(error)),
    };
    let mut doc = gsh_core::strip_bom(&original)
        .parse::<toml_edit::DocumentMut>()
        .map_err(Error::Document)?;
    let table = table(&mut doc, "localsend")?;
    table.remove("enabled");
    table.insert("alwaysOn", toml_edit::value(localsend.always_on));
    table.insert("alias", toml_edit::value(localsend.alias.trim()));
    table.insert("receiveDir", toml_edit::value(localsend.receive_dir.trim()));
    table.insert(
        "maxFileMb",
        toml_edit::value(i64::from(localsend.max_file_mb)),
    );
    table.insert("maxFiles", toml_edit::value(localsend.max_files as i64));
    let contents = doc.to_string();
    let config = gsh_config::load::parse(path, &contents).map_err(Error::Config)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    super::write_atomic(path, &contents)?;
    Ok(config)
}

/// Persiste `[island]` (`onlyWhenActive` e `reducedMotion`), preservando o restante do TOML.
pub fn save_island(
    path: &Path,
    island: &gsh_config::schema::Island,
) -> Result<gsh_config::Config, Error> {
    let _ = gsh_config::load(path).map_err(Error::Config)?;
    let original = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(error)),
    };
    let mut doc = gsh_core::strip_bom(&original)
        .parse::<toml_edit::DocumentMut>()
        .map_err(Error::Document)?;
    let island_table = table(&mut doc, "island")?;
    island_table.insert("onlyWhenActive", toml_edit::value(island.only_when_active));
    island_table.insert("reducedMotion", toml_edit::value(island.reduced_motion));
    island_table.insert("overlay", toml_edit::value(island.overlay));
    island_table.insert(
        "monitor",
        toml_edit::value(i64::try_from(island.monitor).unwrap_or(32)),
    );
    island_table.insert("offsetX", toml_edit::value(i64::from(island.offset_x)));
    island_table.insert("offsetY", toml_edit::value(i64::from(island.offset_y)));
    let contents = doc.to_string();
    let config = gsh_config::load::parse(path, &contents).map_err(Error::Config)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    super::write_atomic(path, &contents)?;
    Ok(config)
}

/// Persiste `[assistant]`, preservando o restante do TOML.
pub fn save_assistant(
    path: &Path,
    assistant: &gsh_config::schema::Assistant,
) -> Result<gsh_config::Config, Error> {
    let _ = gsh_config::load(path).map_err(Error::Config)?;
    let original = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(error)),
    };
    let mut doc = gsh_core::strip_bom(&original)
        .parse::<toml_edit::DocumentMut>()
        .map_err(Error::Document)?;
    table(&mut doc, "assistant")?.insert("name", toml_edit::value(assistant.name.as_str()));
    let contents = doc.to_string();
    let config = gsh_config::load::parse(path, &contents).map_err(Error::Config)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    super::write_atomic(path, &contents)?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_assistant_keeps_the_rest_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "# meu\ninterfaceSize = 15.0\n").unwrap();
        let assistant = gsh_config::schema::Assistant {
            name: "Jarvis".into(),
        };
        let config = save_assistant(&path, &assistant).unwrap();
        assert_eq!(config.assistant.name, "Jarvis");
        assert_eq!(config.interface_size, 15.0);
        assert!(std::fs::read_to_string(&path).unwrap().contains("# meu"));
    }
    use gsh_config::schema::AppThemeMode;

    #[test]
    fn chat_preferences_preserve_config_and_validate_values() {
        let dir = std::env::temp_dir().join(format!("gsh-chat-preferences-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "future = 'keep'\n").unwrap();
        let config = save_chat_preference(&path, "permissionMode", "acceptEdits").unwrap();
        assert_eq!(config.chat.permission_mode, "acceptEdits");
        let config = save_chat_preference(&path, "effort", "xhigh").unwrap();
        assert_eq!(config.chat.effort, "xhigh");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("future = 'keep'"));
        assert!(matches!(
            save_chat_preference(&path, "permissionMode", "unknown"),
            Err(Error::InvalidSection)
        ));
        assert!(matches!(
            save_chat_preference(&path, "effort", "high\n[terminal]"),
            Err(Error::InvalidSection)
        ));
    }

    #[test]
    fn scenery_preference_round_trips_without_losing_other_settings() {
        let dir = std::env::temp_dir().join(format!("gsh-farm-scenery-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "future = 'keep'\n[farm.team]\nenabled = true\n").unwrap();
        let config = save_farm_scenery(&path, gsh_config::schema::FarmScenery::Office).unwrap();
        assert_eq!(config.farm.scenery, gsh_config::schema::FarmScenery::Office);
        assert!(config.farm.team.enabled);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("future = 'keep'"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn farm_plot_positions_round_trip_and_validate_paths_and_slots() {
        let dir = std::env::temp_dir().join(format!("gsh-farm-plots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "future = 'keep'\n").unwrap();
        let positions = std::collections::BTreeMap::from([(String::from("/work/a"), 2usize)]);
        let config = save_farm_plots(&path, &positions).unwrap();
        assert_eq!(config.farm.plots, positions);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("future = 'keep'"));
        assert!(matches!(
            save_farm_plots(
                &path,
                &std::collections::BTreeMap::from([(String::from("bad\nkey"), 0)])
            ),
            Err(Error::InvalidSection)
        ));
        assert!(matches!(
            save_farm_plots(
                &path,
                &std::collections::BTreeMap::from([(String::from("/work/a"), 4096)])
            ),
            Err(Error::InvalidSection)
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sections_round_trip_and_invalid_values_do_not_write() {
        let dir = std::env::temp_dir().join(format!("gsh-controls-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(
            &path,
            "future = 'keep'\n[terminal]\nfutureTerm = 7\n[editor]\nfutureEditor = true\n",
        )
        .unwrap();
        let mut s = Settings {
            section: Section::Appearance,
            interface_size: "18".into(),
            theme_mode: AppThemeMode::Dark,
            ..Settings::default()
        };
        let config = save(&path, &s).unwrap();
        assert_eq!(config.interface_size, 18.0);
        assert_eq!(config.theme_mode, AppThemeMode::Dark);
        s.transcript_width = gsh_config::schema::TranscriptWidth::Wide;
        assert_eq!(
            save(&path, &s).unwrap().chat.transcript_width,
            gsh_config::schema::TranscriptWidth::Wide
        );
        s.section = Section::Terminal;
        s.shell = "/bin/sh".into();
        s.scrollback = "1234".into();
        s.terminal_size = "16".into();
        let config = save(&path, &s).unwrap();
        assert_eq!(config.terminal.shell.as_deref(), Some("/bin/sh"));
        assert_eq!(config.terminal.scrollback, 1234);
        assert_eq!(config.terminal_size, Some(16.0));
        s.section = Section::Editor;
        s.tab_size = "2".into();
        s.highlight = false;
        s.wrap = true;
        let config = save(&path, &s).unwrap();
        assert_eq!(config.editor.tab_size, 2);
        assert!(!config.editor.syntax_highlight);
        assert!(config.editor.word_wrap);
        s.current.remote_hosts = vec![gsh_config::schema::RemoteHost {
            id: "host-1".into(),
            name: "Dev".into(),
            ssh_target: "dev@example.test".into(),
            port: 2222,
            auth: gsh_config::schema::RemoteHostAuth::Key,
            identity_file: Some("/home/user/.ssh/id_ed25519".into()),
        }];
        s.section = Section::RemoteHosts;
        let hosts_saved = save(&path, &s).unwrap();
        assert_eq!(
            hosts_saved
                .remote_hosts
                .first()
                .map(|host| host.ssh_target.as_str()),
            Some("dev@example.test")
        );
        s.section = Section::Notifications;
        s.notifications = false;
        s.permission_sound = false;
        s.current.sound.volume = 37.0;
        s.current
            .sound
            .events
            .insert(gsh_config::schema::SoundEvent::TurnDone, false);
        s.current
            .sound
            .on_active_tab
            .insert(gsh_config::schema::SoundEvent::ActionRequired, true);
        s.current.sound.files.insert(
            gsh_config::schema::SoundEvent::TurnDone,
            "/tmp/finish.wav".into(),
        );
        assert!(!save(&path, &s).unwrap().notifications_enabled);
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("future = 'keep'"));
        assert!(saved.contains("futureTerm = 7"));
        assert!(saved.contains("futureEditor = true"));
        s.section = Section::Terminal;
        s.shell = " ".into();
        assert!(matches!(save(&path, &s), Err(Error::InvalidShell)));
        s.shell = "/bin/sh".into();
        s.scrollback = "999".into();
        assert!(matches!(save(&path, &s), Err(Error::InvalidScrollback)));
        s.scrollback = "1234".into();
        s.terminal_size = "NaN".into();
        assert!(matches!(save(&path, &s), Err(Error::InvalidTerminalSize)));
        s.section = Section::Editor;
        s.tab_size = "3".into();
        assert!(matches!(save(&path, &s), Err(Error::InvalidTabSize)));
        s.section = Section::Appearance;
        s.interface_size = "23".into();
        assert!(matches!(save(&path, &s), Err(Error::InvalidInterfaceSize)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        let reread = gsh_config::load(&path).unwrap();
        assert_eq!(reread.terminal.scrollback, 1234);
        assert_eq!(reread.editor.tab_size, 2);
        assert!(!reread.notifications_enabled);
        assert_eq!(reread.sound.volume, 37.0);
        assert_eq!(
            reread
                .sound
                .events
                .get(&gsh_config::schema::SoundEvent::TurnDone),
            Some(&false)
        );
        assert_eq!(
            reread
                .sound
                .on_active_tab
                .get(&gsh_config::schema::SoundEvent::ActionRequired),
            Some(&true)
        );
        assert_eq!(
            reread
                .sound
                .files
                .get(&gsh_config::schema::SoundEvent::TurnDone)
                .map(String::as_str),
            Some("/tmp/finish.wav")
        );
        s.current
            .sound
            .files
            .remove(&gsh_config::schema::SoundEvent::TurnDone);
        s.section = Section::Notifications;
        assert!(save(&path, &s).unwrap().sound.files.is_empty());
        assert_eq!(
            reread.chat.transcript_width,
            gsh_config::schema::TranscriptWidth::Wide
        );
        assert_eq!(
            reread
                .sound
                .events
                .get(&gsh_config::schema::SoundEvent::ActionRequired),
            Some(&false)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn old_config_fills_new_defaults() {
        let cfg = gsh_config::load::parse(
            Path::new("config.toml"),
            "[terminal]\nengine = 'xterm'\n[editor]\nengine = 'gsh'\n",
        )
        .unwrap();
        assert!(cfg.terminal.shell.is_none());
        assert_eq!(cfg.terminal.scrollback, 10_000);
        assert_eq!(cfg.editor.tab_size, 4);
        assert!(cfg.editor.syntax_highlight);
        assert!(!cfg.editor.word_wrap);
    }

    #[test]
    fn team_settings_are_saved_in_flutter_compatible_toml_and_keep_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("gsh-team-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "futureKey = 'keep'\n[farm]\nscenery = 'office'\n").unwrap();
        let config = save_team(
            &path,
            &FarmTeam {
                enabled: true,
                name: " core ".into(),
                me: " Ana ".into(),
                show_titles: true,
                network: " 192.168.1.0/24 ".into(),
                secret: "segredo".into(),
                door_ask: true,
                door_allow: "ana, bia".into(),
            },
        )
        .unwrap();
        assert_eq!(config.farm.scenery, gsh_config::schema::FarmScenery::Office);
        assert!(config.farm.team.enabled);
        assert_eq!(config.farm.team.name, "core");
        assert_eq!(config.farm.team.me, "Ana");
        assert_eq!(config.farm.team.network, "192.168.1.0/24");
        assert_eq!(config.farm.team.secret, "segredo");
        let contents = std::fs::read_to_string(&path).unwrap();
        assert!(contents.contains("futureKey = 'keep'"));
        assert!(contents.contains("doorAllow = \"ana, bia\""));
        save_team(&path, &FarmTeam::default()).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("secret ="));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn localsend_settings_are_saved_and_keep_unknown_keys() {
        let dir =
            std::env::temp_dir().join(format!("gsh-localsend-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "futureKey = 'keep'\n").unwrap();
        let config = save_localsend(
            &path,
            &gsh_config::schema::LocalSend {
                always_on: true,
                alias: " GSH sala ".into(),
                receive_dir: " /tmp/recebidos ".into(),
                max_file_mb: 64,
                max_files: 8,
            },
        )
        .unwrap();
        assert!(config.localsend.always_on);
        assert_eq!(config.localsend.alias, "GSH sala");
        assert_eq!(config.localsend.receive_dir, "/tmp/recebidos");
        assert_eq!(config.localsend.max_file_mb, 64);
        assert_eq!(config.localsend.max_files, 8);
        let contents = std::fs::read_to_string(&path).unwrap();
        assert!(contents.contains("futureKey = 'keep'"));
        assert!(contents.contains("[localsend]"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn island_settings_are_saved_and_keep_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("gsh-island-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "futureKey = 'keep'\n").unwrap();
        let config = save_island(
            &path,
            &gsh_config::schema::Island {
                only_when_active: true,
                reduced_motion: true,
                media: true,
                overlay: true,
                monitor: 0,
                offset_x: 12,
                offset_y: -8,
            },
        )
        .unwrap();
        assert!(config.island.only_when_active);
        assert!(config.island.reduced_motion);
        assert!(config.island.media);
        assert!(config.island.overlay);
        assert_eq!(config.island.offset_x, 12);
        assert_eq!(config.island.offset_y, -8);
        let contents = std::fs::read_to_string(&path).unwrap();
        assert!(contents.contains("futureKey = 'keep'"));
        assert!(contents.contains("onlyWhenActive = true"));
        assert!(contents.contains("reducedMotion = true"));
        assert!(contents.contains("overlay = true"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
