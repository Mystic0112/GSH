//! Cabeçalho compacto do painel de controle de versão.
use crate::{git_panel::GitMsg, git_state::GitState, labels, pane_chrome, theme};
use iced::widget::{button, container, row, text, tooltip, Space};
use iced::{Border, Element, Fill, Theme};

fn icon_tab<'a>(
    glyph: &'static str,
    tip: &'static str,
    active: bool,
    msg: GitMsg,
) -> Element<'a, GitMsg> {
    let button = button(
        container(text(glyph).font(theme::FONT_ICON).size(theme::SIZE_ICON))
            .center_x(Fill)
            .center_y(Fill),
    )
    .width(28)
    .height(28)
    .padding(0)
    .on_press(msg)
    .style(move |_: &Theme, status| button::Style {
        background: if active {
            Some(theme::palette().accent_soft.into())
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            Some(theme::palette().panel3.into())
        } else {
            None
        },
        text_color: if active {
            theme::palette().text
        } else {
            theme::palette().text3
        },
        border: Border {
            radius: crate::tokens::Radius::Px5.px().into(),
            ..Default::default()
        },
        ..Default::default()
    });
    tooltip(
        button,
        pane_chrome::tip_bubble(tip),
        tooltip::Position::Bottom,
    )
    .into()
}

pub fn view(state: &GitState) -> Element<'_, GitMsg> {
    let title = row![
        text(labels::SOURCE_CONTROL_SECTION_UPPER)
            .font(theme::font_title())
            .size(crate::tokens::TypeRole::Px10.size())
            .color(theme::palette().text3),
        Space::new().width(Fill),
        icon_tab(
            labels::ICON_EDIT_NOTE_OUTLINED,
            labels::GIT_TOOLTIP_CHANGES,
            !state.history_open && !state.branches_open,
            GitMsg::Changes,
        ),
        icon_tab(
            labels::ICON_HISTORY,
            labels::GIT_TOOLTIP_HISTORY,
            state.history_open,
            GitMsg::History,
        ),
    ]
    .align_y(iced::Alignment::Center);
    container(title).padding([6, 12]).into()
}
