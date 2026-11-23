//! Gerenciamento de workspace no rail: renomear, cor e excluir (painel inline
//! aberto com o botão direito sobre o workspace).

use iced::widget::{button, column, container, row, text, text_input, Space};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length, Padding, Theme};

use crate::labels;
use crate::panel_widgets;
use crate::theme;

/// Cores de destaque oferecidas (`0xRRGGBB`).
pub const COLORS: [u32; 8] = [
    0x00E5_484D,
    0x00F7_6B15,
    0x00FF_B224,
    0x0030_A46C,
    0x0012_A594,
    0x0000_91FF,
    0x006E_56CF,
    0x00E9_3D82,
];

/// Estado do painel aberto sobre um workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceMenu {
    pub index: usize,
    pub name: String,
    pub confirm_delete: bool,
}

impl WorkspaceMenu {
    pub fn new(index: usize, name: &str) -> Self {
        Self {
            index,
            name: name.to_owned(),
            confirm_delete: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceMenuAction {
    Open(usize),
    Close,
    Name(String),
    ApplyName,
    Color(Option<u32>),
    AskDelete,
    ConfirmDelete,
}

pub struct WorkspaceMenuActions<'a, M> {
    pub menu: Option<&'a WorkspaceMenu>,
    pub can_delete: bool,
    pub on_action: fn(WorkspaceMenuAction) -> M,
}

pub fn color_of(rgb: u32) -> Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

fn small_button<'a, M: Clone + 'a>(label: &'a str, on_press: M, danger: bool) -> Element<'a, M> {
    button(text(label).size(theme::SIZE_LABEL))
        .padding([4, 10])
        .on_press(on_press)
        .style(move |_: &Theme, status| {
            let p = theme::palette();
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hovered { p.panel3 } else { p.panel2 })),
                text_color: if danger { p.warn } else { p.text },
                border: Border {
                    radius: theme::RADIUS_BUTTON.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        })
        .into()
}

fn swatch<'a, M: Clone + 'a>(color: Option<u32>, selected: bool, on_press: M) -> Element<'a, M> {
    button(Space::new())
        .width(Length::Fixed(18.0))
        .height(Length::Fixed(18.0))
        .on_press(on_press)
        .style(move |_: &Theme, _| {
            let p = theme::palette();
            button::Style {
                background: Some(Background::Color(color.map_or(p.panel3, color_of))),
                border: Border {
                    color: if selected { p.text } else { p.border2 },
                    width: if selected { 2.0 } else { 1.0 },
                    radius: 9.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

/// Painel inline mostrado logo abaixo do workspace.
pub fn card<'a, M: Clone + 'a>(
    menu: &'a WorkspaceMenu,
    current_color: Option<u32>,
    can_delete: bool,
    on_action: fn(WorkspaceMenuAction) -> M,
) -> Element<'a, M> {
    let name = text_input(labels::WORKSPACE_NAME_PLACEHOLDER, &menu.name)
        .on_input(move |value| on_action(WorkspaceMenuAction::Name(value)))
        .on_submit(on_action(WorkspaceMenuAction::ApplyName))
        .size(theme::SIZE_LABEL)
        .padding([5, 8])
        .style(panel_widgets::input_style);

    let mut colors = row![swatch(
        None,
        current_color.is_none(),
        on_action(WorkspaceMenuAction::Color(None))
    )]
    .spacing(6)
    .align_y(Alignment::Center);
    for rgb in COLORS {
        colors = colors.push(swatch(
            Some(rgb),
            current_color == Some(rgb),
            on_action(WorkspaceMenuAction::Color(Some(rgb))),
        ));
    }

    let actions: Element<'a, M> = if menu.confirm_delete {
        column![
            text(labels::WORKSPACE_DELETE_CONFIRM)
                .size(theme::SIZE_LABEL)
                .color(theme::palette().text2),
            row![
                small_button(
                    labels::WORKSPACE_DELETE_YES,
                    on_action(WorkspaceMenuAction::ConfirmDelete),
                    true
                ),
                small_button(
                    labels::WORKSPACE_CANCEL,
                    on_action(WorkspaceMenuAction::Close),
                    false
                ),
            ]
            .spacing(6),
        ]
        .spacing(6)
        .into()
    } else {
        let mut buttons = row![small_button(
            labels::WORKSPACE_RENAME,
            on_action(WorkspaceMenuAction::ApplyName),
            false
        )]
        .spacing(6);
        if can_delete {
            buttons = buttons.push(small_button(
                labels::WORKSPACE_DELETE,
                on_action(WorkspaceMenuAction::AskDelete),
                true,
            ));
        }
        buttons = buttons.push(small_button(
            labels::WORKSPACE_CLOSE,
            on_action(WorkspaceMenuAction::Close),
            false,
        ));
        buttons.into()
    };

    container(column![name, colors, actions].spacing(8))
        .width(Fill)
        .padding(Padding {
            top: 8.0,
            right: 10.0,
            bottom: 10.0,
            left: 10.0,
        })
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(theme::palette().panel)),
            border: Border {
                color: theme::palette().border,
                width: 1.0,
                radius: theme::RADIUS_CARD.into(),
            },
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_of_unpacks_rgb() {
        assert_eq!(color_of(0x00FF_8000), Color::from_rgb8(0xFF, 0x80, 0x00));
    }

    #[test]
    fn menu_starts_without_pending_delete() {
        let menu = WorkspaceMenu::new(2, "Projeto");
        assert_eq!((menu.index, menu.name.as_str()), (2, "Projeto"));
        assert!(!menu.confirm_delete);
    }
}
