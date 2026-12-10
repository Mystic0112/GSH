//! Formulário para criar um workspace remoto persistente por SSH.

use iced::widget::{column, pick_list, text, text_input};
use iced::{Element, Fill};

use crate::{labels, pane_close_dialog, theme};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub host_name: String,
    pub target: String,
    pub saved_hosts: Vec<gsh_config::schema::RemoteHost>,
    pub port: u16,
    pub identity_file: Option<String>,
    pub socket: String,
    pub cwd: String,
    pub error: Option<String>,
    pub connecting: bool,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            name: String::new(),
            host_name: String::new(),
            target: String::new(),
            saved_hosts: Vec::new(),
            port: 22,
            identity_file: None,
            socket: String::new(),
            cwd: String::new(),
            error: None,
            connecting: false,
        }
    }
}

impl Draft {
    pub fn valid(&self) -> bool {
        !self.target.trim().is_empty()
            && !self.target.trim().starts_with('-')
            && self.target.trim().len() <= 255
            && !self.target.chars().any(char::is_control)
            && self.socket.trim().starts_with('/')
            && self.socket.trim().len() <= 107
            && !self.socket.chars().any(char::is_control)
            && self.cwd.trim().starts_with('/')
            && self.cwd.trim().len() <= 4096
            && !self.cwd.chars().any(char::is_control)
            && !self.name.chars().any(char::is_control)
            && self.name.chars().count() <= 96
            && !self.host_name.chars().any(char::is_control)
            && self.host_name.chars().count() <= 96
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    NameChanged(String),
    HostNameChanged(String),
    TargetChanged(String),
    SavedTargetSelected(String),
    SocketChanged(String),
    CwdChanged(String),
    Connect,
    Cancel,
}

pub fn view<'a>(draft: &'a Draft) -> Element<'a, Message> {
    let host_labels = draft
        .saved_hosts
        .iter()
        .map(|host| format!("{} · {}:{}", host.name, host.ssh_target, host.port))
        .collect::<Vec<_>>();
    let selected_host = draft
        .saved_hosts
        .iter()
        .find(|host| host.ssh_target == draft.target && host.port == draft.port)
        .map(|host| format!("{} · {}:{}", host.name, host.ssh_target, host.port));
    let body = column![
        pick_list(host_labels, selected_host, Message::SavedTargetSelected,)
            .placeholder(crate::labels::SETTINGS_REMOTE_HOST_PICK),
        text(labels::REMOTE_WORKSPACE_NAME_LABEL)
            .size(crate::tokens::TypeRole::Px13.size())
            .color(theme::palette().text2),
        text_input(labels::REMOTE_WORKSPACE_NAME_PLACEHOLDER, &draft.name)
            .on_input(Message::NameChanged),
        text(labels::REMOTE_HOST_NAME_LABEL)
            .size(crate::tokens::TypeRole::Px13.size())
            .color(theme::palette().text2),
        text_input(labels::REMOTE_HOST_NAME_PLACEHOLDER, &draft.host_name)
            .on_input(Message::HostNameChanged),
        text(labels::REMOTE_TERMINAL_TARGET_LABEL)
            .size(crate::tokens::TypeRole::Px13.size())
            .color(theme::palette().text2),
        text_input(labels::REMOTE_TERMINAL_TARGET_PLACEHOLDER, &draft.target)
            .on_input(Message::TargetChanged),
        text(labels::REMOTE_TERMINAL_SOCKET_LABEL)
            .size(crate::tokens::TypeRole::Px13.size())
            .color(theme::palette().text2),
        text_input(labels::REMOTE_TERMINAL_SOCKET_PLACEHOLDER, &draft.socket)
            .on_input(Message::SocketChanged),
        text(labels::REMOTE_TERMINAL_CWD_LABEL)
            .size(crate::tokens::TypeRole::Px13.size())
            .color(theme::palette().text2),
        text_input(labels::REMOTE_TERMINAL_CWD_PLACEHOLDER, &draft.cwd)
            .on_input(Message::CwdChanged),
        draft
            .error
            .as_deref()
            .map(|error| text(error.to_owned())
                .size(crate::tokens::TypeRole::Px13.size())
                .color(theme::palette().error))
            .unwrap_or_else(|| {
                text(labels::REMOTE_TERMINAL_HELP)
                    .size(crate::tokens::TypeRole::Px12.size())
                    .color(theme::palette().text2)
            }),
    ]
    .spacing(8)
    .width(Fill)
    .into();
    pane_close_dialog::form(
        text(labels::REMOTE_WORKSPACE_TITLE)
            .font(theme::font_title())
            .size(theme::DIALOG_TITLE_SIZE)
            .color(theme::palette().text)
            .into(),
        body,
        iced::widget::row![
            pane_close_dialog::action(
                labels::WORKSPACE_CANCEL,
                pane_close_dialog::ButtonKind::Outline,
                Some(Message::Cancel),
            ),
            pane_close_dialog::action(
                if draft.connecting {
                    labels::REMOTE_TERMINAL_CONNECTING
                } else {
                    labels::REMOTE_WORKSPACE_CREATE
                },
                pane_close_dialog::ButtonKind::Primary,
                (draft.valid() && !draft.connecting).then_some(Message::Connect),
            ),
        ]
        .spacing(8)
        .into(),
        Some(420.0),
        Message::Cancel,
        Message::Cancel,
    )
}

#[cfg(test)]
mod tests {
    use super::Draft;

    #[test]
    fn requires_safe_ssh_target_and_absolute_socket() {
        let mut draft = Draft::default();
        assert!(!draft.valid());
        draft.target = "-oProxyCommand=bad".into();
        assert!(!draft.valid());
        draft.target = "gsh-home".into();
        assert!(!draft.valid());
        draft.socket = "/home/helio/.gsh/run/gsh-server.sock".into();
        draft.cwd = "/home/helio/project".into();
        assert!(draft.valid());
        draft.cwd = "relative".into();
        assert!(!draft.valid());
        draft.cwd = "/home/dev/project\nssh attacker".into();
        assert!(!draft.valid());
    }
}
