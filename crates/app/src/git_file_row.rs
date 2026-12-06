//! Linha de arquivo alterado com ação de stage ou unstage.
use crate::{git_panel::GitMsg, git_presenter, labels, pane_chrome, panel_widgets, theme};
use iced::widget::{button, row, text, tooltip};
use iced::{Border, Element, Fill, Theme};
pub fn view(
    path: &str,
    status: gsh_git::GitFileStatus,
    staged: bool,
    busy: bool,
    selected: bool,
    staged_count: usize,
) -> Element<'_, GitMsg> {
    let (dir, name) = path
        .rsplit_once('/')
        .map_or((None, path), |(dir, name)| (Some(dir), name));
    let mut content = row![
        text(labels::file_icon_for_name(name))
            .font(theme::FONT_ICON)
            .size(crate::tokens::TypeRole::Px16.size())
            .color(git_presenter::status_color(status)),
        text(name)
            .font(theme::font_body_medium())
            .size(theme::SIZE_LABEL)
            .color(git_presenter::status_color(status))
    ];
    if let Some(dir) = dir {
        content = content.push(
            text(format!(" {dir}"))
                .font(theme::font_body())
                .size(crate::tokens::TypeRole::Px11.size())
                .color(theme::palette().text3),
        );
    }
    let select = button(content.clip(true))
        .width(Fill)
        .height(26)
        .padding([2, 3])
        .on_press_maybe((!busy).then(|| GitMsg::Diff(path.to_owned(), staged)))
        .style(move |_: &Theme, state| button::Style {
            background: if selected {
                Some(theme::palette().panel2.into())
            } else if matches!(state, button::Status::Hovered | button::Status::Pressed) {
                Some(theme::palette().panel3.into())
            } else {
                None
            },
            text_color: theme::palette().text,
            border: Border {
                radius: crate::tokens::Radius::Px5.px().into(),
                ..Default::default()
            },
            ..Default::default()
        });
    let action = if staged {
        GitMsg::Unstage(path.to_owned())
    } else {
        GitMsg::Stage(path.to_owned())
    };
    let mut actions = row![
        select,
        tooltip(
            panel_widgets::ghost(
                if staged {
                    labels::ICON_MINUS
                } else {
                    labels::ICON_PLUS
                },
                (!busy).then_some(action),
                false,
            ),
            pane_chrome::tip_bubble(if staged {
                labels::GIT_UNSTAGE
            } else {
                labels::GIT_STAGE
            }),
            tooltip::Position::Top,
        )
    ];
    actions = actions.push(tooltip(
        panel_widgets::ghost(
            labels::ICON_DELETE_OUTLINE,
            (!busy).then(|| GitMsg::RequestDiscard(vec![path.to_owned()])),
            false,
        ),
        pane_chrome::tip_bubble(labels::GIT_DISCARD_FILE),
        tooltip::Position::Top,
    ));
    if staged || staged_count > 0 {
        actions = actions.push(tooltip(
            panel_widgets::ghost(
                labels::ICON_EDIT,
                (!busy).then(|| GitMsg::CommitFile(path.to_owned(), staged)),
                false,
            ),
            pane_chrome::tip_bubble(labels::GIT_COMMIT_FILE),
            tooltip::Position::Top,
        ));
    }
    actions.align_y(iced::Alignment::Center).into()
}
