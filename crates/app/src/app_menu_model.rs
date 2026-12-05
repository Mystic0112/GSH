//! Fonte declarativa única para a barra de menus Linux e seus atalhos.

use crate::labels;
use crate::pane_tree::PaneMove;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    NewTerminal,
    NewChat,
    NewChatRight,
    OpenWorkspace,
    OpenSettings,
    CheckForUpdates,
    Quit,
    MinimizeWindow,
    ZoomWindow,
    SaveFile,
    DiscardFile,
    #[cfg(target_os = "linux")]
    FormatFile,
    ToggleWorkspacePanel,
    ToggleFiles,
    SplitRight,
    SplitDown,
    PreviousWorkspace,
    NextWorkspace,
    ZoomIn,
    ZoomOut,
    ActualSize,
    SelectTab(u8),
    SelectLastTab,
    FocusPane(crate::pane_tree::PaneMove),
}

#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub group: &'static str,
    /// Rótulo do submenu em que o item mora (`MenuBarMenu` aninhado), se houver.
    pub submenu: Option<&'static str>,
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: Option<&'static str>,
    pub action: Action,
}

pub const ENTRIES: &[Entry] = &[
    Entry {
        group: "Arquivo",
        submenu: None,
        id: "newTerminal",
        label: labels::MENU_NEW_TERMINAL,
        shortcut: Some("Ctrl+T"),
        action: Action::NewTerminal,
    },
    Entry {
        group: "Arquivo",
        submenu: None,
        id: "newChat",
        label: labels::MENU_NEW_CHAT,
        shortcut: Some("Ctrl+Shift+L"),
        action: Action::NewChat,
    },
    Entry {
        group: "Arquivo",
        submenu: None,
        id: "newChatRight",
        label: labels::MENU_NEW_CHAT_RIGHT,
        shortcut: Some("Ctrl+Shift+J"),
        action: Action::NewChatRight,
    },
    Entry {
        group: "Arquivo",
        submenu: None,
        id: "openWorkspace",
        label: labels::MENU_OPEN_WORKSPACE,
        shortcut: Some("Ctrl+O"),
        action: Action::OpenWorkspace,
    },
    Entry {
        group: "GSH",
        submenu: None,
        id: "openSettings",
        label: labels::MENU_SETTINGS,
        shortcut: Some("Ctrl+,"),
        action: Action::OpenSettings,
    },
    Entry {
        group: "GSH",
        submenu: None,
        id: "checkForUpdates",
        label: labels::MENU_CHECK_UPDATES,
        shortcut: None,
        action: Action::CheckForUpdates,
    },
    Entry {
        group: "GSHExit",
        submenu: None,
        id: "quit",
        label: labels::MENU_QUIT,
        shortcut: None,
        action: Action::Quit,
    },
    Entry {
        group: "ArquivoEdit",
        submenu: None,
        id: "save",
        label: labels::MENU_SAVE,
        shortcut: Some("Ctrl+S"),
        action: Action::SaveFile,
    },
    Entry {
        group: "ArquivoEdit",
        submenu: None,
        id: "discard",
        label: labels::MENU_DISCARD,
        shortcut: None,
        action: Action::DiscardFile,
    },
    Entry {
        group: "Exibir",
        submenu: None,
        id: "toggleWorkspacePanel",
        label: labels::MENU_TOGGLE_WORKSPACES,
        shortcut: Some("Ctrl+B"),
        action: Action::ToggleWorkspacePanel,
    },
    Entry {
        group: "Exibir",
        submenu: None,
        id: "toggleFiles",
        label: labels::MENU_TOGGLE_FILES,
        shortcut: Some("Ctrl+Shift+B"),
        action: Action::ToggleFiles,
    },
    #[cfg(target_os = "linux")]
    Entry {
        group: "ArquivoEdit",
        submenu: None,
        id: "format",
        label: labels::MENU_FORMAT,
        shortcut: Some("Ctrl+Shift+F"),
        action: Action::FormatFile,
    },
    Entry {
        group: "Exibir",
        submenu: None,
        id: "splitRight",
        label: labels::MENU_SPLIT_RIGHT,
        shortcut: Some("Ctrl+D"),
        action: Action::SplitRight,
    },
    Entry {
        group: "Exibir",
        submenu: None,
        id: "splitDown",
        label: labels::MENU_SPLIT_DOWN,
        shortcut: Some("Ctrl+Shift+D"),
        action: Action::SplitDown,
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_FOCUS_PANE),
        id: "focusPaneLeft",
        label: labels::MENU_FOCUS_LEFT,
        shortcut: None,
        action: Action::FocusPane(PaneMove::Left),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_FOCUS_PANE),
        id: "focusPaneRight",
        label: labels::MENU_FOCUS_RIGHT,
        shortcut: None,
        action: Action::FocusPane(PaneMove::Right),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_FOCUS_PANE),
        id: "focusPaneUp",
        label: labels::MENU_FOCUS_UP,
        shortcut: None,
        action: Action::FocusPane(PaneMove::Up),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_FOCUS_PANE),
        id: "focusPaneDown",
        label: labels::MENU_FOCUS_DOWN,
        shortcut: None,
        action: Action::FocusPane(PaneMove::Down),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_SELECT_TAB),
        id: "selectTab1",
        label: labels::MENU_TAB_LABELS[0],
        shortcut: Some("Ctrl+1"),
        action: Action::SelectTab(0),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_SELECT_TAB),
        id: "selectTab2",
        label: labels::MENU_TAB_LABELS[1],
        shortcut: Some("Ctrl+2"),
        action: Action::SelectTab(1),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_SELECT_TAB),
        id: "selectTab3",
        label: labels::MENU_TAB_LABELS[2],
        shortcut: Some("Ctrl+3"),
        action: Action::SelectTab(2),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_SELECT_TAB),
        id: "selectTab4",
        label: labels::MENU_TAB_LABELS[3],
        shortcut: Some("Ctrl+4"),
        action: Action::SelectTab(3),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_SELECT_TAB),
        id: "selectTab5",
        label: labels::MENU_TAB_LABELS[4],
        shortcut: Some("Ctrl+5"),
        action: Action::SelectTab(4),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_SELECT_TAB),
        id: "selectTab6",
        label: labels::MENU_TAB_LABELS[5],
        shortcut: Some("Ctrl+6"),
        action: Action::SelectTab(5),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_SELECT_TAB),
        id: "selectTab7",
        label: labels::MENU_TAB_LABELS[6],
        shortcut: Some("Ctrl+7"),
        action: Action::SelectTab(6),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_SELECT_TAB),
        id: "selectTab8",
        label: labels::MENU_TAB_LABELS[7],
        shortcut: Some("Ctrl+8"),
        action: Action::SelectTab(7),
    },
    Entry {
        group: "Exibir",
        submenu: Some(labels::MENU_SELECT_TAB),
        id: "selectLastTab",
        label: labels::MENU_LAST_TAB,
        shortcut: Some("Ctrl+9"),
        action: Action::SelectLastTab,
    },
    Entry {
        group: "Exibir",
        submenu: None,
        id: "previousWorkspace",
        label: labels::MENU_PREVIOUS_WORKSPACE,
        shortcut: Some("Ctrl+Shift+N"),
        action: Action::PreviousWorkspace,
    },
    Entry {
        group: "Exibir",
        submenu: None,
        id: "nextWorkspace",
        label: labels::MENU_NEXT_WORKSPACE,
        shortcut: Some("Ctrl+Shift+M"),
        action: Action::NextWorkspace,
    },
    Entry {
        group: "Exibir",
        submenu: None,
        id: "zoomIn",
        label: labels::MENU_ZOOM_IN,
        shortcut: Some("Ctrl+="),
        action: Action::ZoomIn,
    },
    Entry {
        group: "Exibir",
        submenu: None,
        id: "zoomOut",
        label: labels::MENU_ZOOM_OUT,
        shortcut: Some("Ctrl+-"),
        action: Action::ZoomOut,
    },
    Entry {
        group: "Exibir",
        submenu: None,
        id: "actualSize",
        label: labels::MENU_ACTUAL_SIZE,
        shortcut: Some("Ctrl+0"),
        action: Action::ActualSize,
    },
    Entry {
        group: "Janela",
        submenu: None,
        id: "minimizeWindow",
        label: labels::MENU_MINIMIZE_WINDOW,
        shortcut: None,
        action: Action::MinimizeWindow,
    },
    Entry {
        group: "Janela",
        submenu: None,
        id: "zoomWindow",
        label: labels::MENU_ZOOM_WINDOW,
        shortcut: None,
        action: Action::ZoomWindow,
    },
];

/// Validates the editable `Ctrl+...` binding syntax. Linux maps the primary modifier to Ctrl.
pub fn valid_binding(value: &str) -> bool {
    let mut has_key = false;
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    for part in value.split('+') {
        let normalized = part.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "ctrl" if !ctrl => ctrl = true,
            "shift" if !shift => shift = true,
            "alt" if !alt => alt = true,
            key_part if !has_key && (key_part.len() == 1 || key_part == "comma") => has_key = true,
            _ => return false,
        }
    }
    ctrl && has_key
}

pub fn binding<'a>(
    entry: &'a Entry,
    overrides: &'a std::collections::BTreeMap<String, String>,
) -> Option<&'a str> {
    overrides
        .get(entry.id)
        .map(String::as_str)
        .filter(|value| valid_binding(value))
        .or(entry.shortcut)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{binding, valid_binding, Action, Entry, ENTRIES};

    #[test]
    fn accepts_only_supported_configurable_linux_bindings() {
        for value in [
            "Ctrl+T",
            "Ctrl+Shift+1",
            "Ctrl+Alt+U",
            "Ctrl+,",
            "Ctrl+comma",
        ] {
            assert!(valid_binding(value), "{value}");
        }
        for value in ["T", "Ctrl+Alt+Shift", "Ctrl+T+X", "Ctrl+Ctrl+T", "Ctrl+"] {
            assert!(!valid_binding(value), "{value}");
        }
    }

    #[test]
    fn invalid_override_falls_back_to_the_declared_shortcut() {
        let entry = Entry {
            group: "Arquivo",
            submenu: None,
            id: "newTerminal",
            label: "Novo terminal",
            shortcut: Some("Ctrl+T"),
            action: Action::NewTerminal,
        };
        let overrides = BTreeMap::from([("newTerminal".to_owned(), "Alt+T".to_owned())]);
        assert_eq!(binding(&entry, &overrides), Some("Ctrl+T"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn menu_uses_format_shortcut_and_omits_non_flutter_actions() {
        assert!(ENTRIES.iter().any(|entry| {
            entry.action == Action::FormatFile
                && entry.shortcut == Some("Ctrl+Shift+F")
                && entry.label == super::labels::MENU_FORMAT
        }));
        assert!(!ENTRIES
            .iter()
            .any(|entry| { entry.id == "searchInFiles" || entry.id == "newRemoteTerminal" }));
    }
}
