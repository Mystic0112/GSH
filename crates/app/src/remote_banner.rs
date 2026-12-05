//! Faixa de "host remoto fora do ar" abaixo da barra superior (`RemoteDisconnectedBanner` de
//! `remote_disconnected_banner.dart`): ícone `cloud_off` de 15px, texto de 12px e o botão
//! "Reconectar" no estado indisponível e estado online quando conectado.

use iced::widget::{button, container, row, text, Space};
use iced::{Alignment, Background, Border, Element, Fill, Padding, Theme};

use crate::{labels, remote_ssh::Phase, theme, Msg};

const ICON_SIZE: f32 = 15.0;
const ICON_GAP: f32 = 8.0;
const TEXT_SIZE: f32 = 12.0;
const BUTTON_RADIUS: f32 = 6.0;

pub fn label(phase: Phase, host: &str) -> Option<String> {
    match phase {
        Phase::Connected => Some(labels::remote_connected(host)),
        Phase::Connecting => Some(labels::remote_connecting(host)),
        Phase::Reconnecting => Some(labels::remote_reconnecting(host)),
        Phase::Offline => Some(labels::remote_offline(host)),
    }
}

pub fn reconnect_message(id: crate::TermId) -> Msg {
    Msg::ReconnectRemote(id)
}

/// `on_reconnect` `None` esconde o botão (só quando não há o que antecipar).
pub fn view<'a, M: Clone + 'a>(
    phase: Phase,
    label: String,
    on_reconnect: Option<M>,
) -> Element<'a, M> {
    let color = if phase == Phase::Connected {
        theme::palette().online
    } else {
        theme::palette().warn
    };
    let mut content = row![
        text(if phase == Phase::Connected {
            labels::ICON_CLOUD
        } else {
            labels::ICON_CLOUD_OFF
        })
        .font(theme::FONT_ICON)
        .size(ICON_SIZE)
        .color(color),
        Space::new().width(ICON_GAP),
        container(
            text(label)
                .font(theme::FONT_BODY)
                .size(TEXT_SIZE)
                .color(color)
                .wrapping(text::Wrapping::None),
        )
        .width(Fill),
    ]
    .align_y(Alignment::Center);
    if let Some(message) = on_reconnect {
        content = content.push(
            button(
                text(labels::REMOTE_RECONNECT)
                    .font(theme::FONT_BODY)
                    .size(TEXT_SIZE)
                    .color(color),
            )
            .padding([4, 10])
            .on_press(message)
            .style(|_: &Theme, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then(|| Background::Color(theme::palette().panel3)),
                text_color: theme::palette().warn,
                border: Border {
                    radius: BUTTON_RADIUS.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
    }
    container(content)
        .width(Fill)
        .padding(Padding {
            top: 6.0,
            right: 10.0,
            bottom: 6.0,
            left: 10.0,
        })
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(theme::palette().panel2)),
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_phases_control_banner_text() {
        assert_eq!(
            label(Phase::Connecting, "dev"),
            Some("Conectando a dev…".into())
        );
        assert_eq!(
            label(Phase::Reconnecting, "dev"),
            Some("Reconectando a dev…".into())
        );
        assert_eq!(label(Phase::Offline, "dev"), Some("dev offline".into()));
        assert_eq!(
            label(Phase::Connected, "dev"),
            Some("Conectado a dev".into())
        );
    }

    #[test]
    fn reconnect_button_emits_reconnect_message() {
        assert!(matches!(reconnect_message(42), Msg::ReconnectRemote(42)));
    }
}
