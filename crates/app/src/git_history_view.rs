//! Histórico do Git em timeline.
use crate::{git_panel::GitMsg, git_presenter, git_state::GitState, labels, theme};
use iced::widget::{button, column, container, pick_list, row, scrollable, text, Space};
use iced::{Border, Element, Fill};

pub fn view(state: &GitState) -> Element<'_, GitMsg> {
    let mut list = column![].spacing(8).padding([10, 12]);
    if let Some(status) = state.history_status.as_ref().or(state.status.as_ref()) {
        let branch = row![
            text(labels::ICON_GIT_BRANCH)
                .font(theme::FONT_ICON)
                .size(crate::tokens::TypeRole::Px14.size())
                .color(theme::palette().text3),
            text(&status.branch)
                .font(theme::font_body_medium())
                .size(theme::SIZE_LABEL)
                .color(theme::palette().text),
            Space::new().width(Fill),
            text(labels::GIT_BRANCH_CURRENT)
                .font(theme::font_body())
                .size(theme::SIZE_BADGE)
                .color(theme::palette().text3),
        ]
        .align_y(iced::Alignment::Center);
        list = list.push(container(branch).padding([4, 2]));
    }
    if state.history_repositories.len() > 1 {
        let repositories = state
            .history_repositories
            .iter()
            .filter_map(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .collect::<Vec<_>>();
        let selected = state
            .history_repo
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        list = list.push(
            pick_list(repositories, selected, GitMsg::SelectHistoryRepo)
                .placeholder(labels::GIT_HISTORY_REPOSITORY)
                .text_size(theme::SIZE_BADGE),
        );
    }
    if let Some(root) = state.history_repo.as_ref().or(state.root.as_ref()) {
        list = list.push(
            text(format!(
                "{}: {}",
                labels::GIT_HISTORY_REPOSITORY,
                root.display()
            ))
            .font(theme::font_body())
            .size(theme::SIZE_BADGE)
            .color(theme::palette().text3),
        );
    }
    if state.history.is_empty() {
        list = list.push(
            container(
                text(labels::GIT_HISTORY_EMPTY)
                    .font(theme::font_body())
                    .size(theme::SIZE_LABEL)
                    .color(theme::palette().text3),
            )
            .width(Fill)
            .center_x(Fill)
            .padding([14, 0]),
        );
    }
    for (index, commit) in state.history.iter().enumerate() {
        let (title, meta) = git_presenter::commit(commit);
        let marker = container(Space::new().width(7).height(7)).style(|_| container::Style {
            background: Some(theme::palette().accent.into()),
            border: Border {
                radius: crate::tokens::Radius::Px4.px().into(),
                ..Default::default()
            },
            ..Default::default()
        });
        let mut details = column![
            text(title)
                .font(if index == 0 {
                    theme::font_title()
                } else {
                    theme::font_body_medium()
                })
                .size(theme::SIZE_LABEL)
                .color(theme::palette().text),
            text(meta)
                .font(theme::FONT_MONO)
                .size(crate::tokens::TypeRole::Px10.size())
                .color(theme::palette().text3),
        ]
        .spacing(3);
        if !commit.refs.is_empty() {
            let refs = commit.refs.iter().fold(row![].spacing(4), |chips, label| {
                chips.push(
                    container(
                        text(label)
                            .font(theme::font_body())
                            .size(theme::SIZE_BADGE)
                            .color(theme::palette().accent_text),
                    )
                    .padding([2, 5])
                    .style(|_| container::Style {
                        background: Some(theme::palette().accent_soft.into()),
                        border: Border {
                            radius: crate::tokens::Radius::Px4.px().into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                )
            });
            details = details.push(refs);
        }
        details = details.push(
            button(
                text(if state.expanded_commit.as_deref() == Some(&commit.hash) {
                    labels::GIT_HISTORY_HIDE_FILES
                } else {
                    labels::GIT_HISTORY_FILES
                })
                .size(theme::SIZE_BADGE),
            )
            .padding([2, 4])
            .style(theme::ghost_button)
            .on_press(GitMsg::ExpandCommit(commit.hash.clone())),
        );
        if state.expanded_commit.as_deref() == Some(&commit.hash) {
            if let Some(files) = state.commit_files.get(&commit.hash) {
                if files.is_empty() {
                    details = details.push(
                        text(labels::GIT_HISTORY_NO_FILES)
                            .size(theme::SIZE_BADGE)
                            .color(theme::palette().text3),
                    );
                }
                for (status, path) in files {
                    details = details.push(
                        button(
                            text(format!("{status}  {path}"))
                                .font(theme::FONT_MONO)
                                .size(theme::SIZE_BADGE),
                        )
                        .padding([2, 4])
                        .style(theme::ghost_button)
                        .on_press(GitMsg::OpenRevisionDiff(commit.hash.clone(), path.clone())),
                    );
                }
            } else {
                details = details.push(
                    text(labels::GIT_LOADING)
                        .size(theme::SIZE_BADGE)
                        .color(theme::palette().text3),
                );
            }
        }
        list = list.push(
            row![
                iced::widget::stack![
                    row![
                        Space::new().width(7),
                        container(Space::new().width(1).height(Fill))
                            .width(1)
                            .height(Fill)
                            .style(|_| container::Style {
                                background: Some(theme::palette().border.into()),
                                ..Default::default()
                            }),
                        Space::new().width(8),
                    ]
                    .height(Fill),
                    container(marker).width(16).height(Fill).center_x(Fill),
                ]
                .height(Fill),
                details,
            ]
            .spacing(6)
            .align_y(iced::Alignment::Start),
        );
    }
    scrollable(list).height(Fill).into()
}
