//! Controles dos viewers de documentos especializados.

use std::path::Path;

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, space, stack, text, text_editor,
    text_input,
};
use iced::{Element, Fill, Length};

use crate::document_viewers::KanbanDocument;
use crate::file_viewer::FileViewerMsg;
use crate::notebook_viewers::{NotebookDocument, NotebookSort};
use crate::{labels, theme};

pub fn kanban_body(path: &Path, document: &KanbanDocument) -> Element<'static, FileViewerMsg> {
    let path = path.to_path_buf();
    if document.columns.is_empty() {
        return container(text(labels::KANBAN_NO_COLUMNS).color(theme::palette().text3))
            .padding(24)
            .center_x(Fill)
            .center_y(Fill)
            .into();
    }
    if document.list_view {
        return kanban_list_body(&path, document);
    }
    let query = document.filter.trim().to_lowercase();
    let filter = text_input(labels::KANBAN_FILTER, &document.filter)
        .on_input({
            let path = path.clone();
            move |query| FileViewerMsg::SetKanbanFilter(path.clone(), query)
        })
        .padding([6, 8])
        .width(Length::Fixed(210.0));
    let add_column = text_input(labels::KANBAN_NEW_COLUMN, &document.new_column_name)
        .on_input({
            let path = path.clone();
            move |name| FileViewerMsg::SetKanbanColumnDraft(path.clone(), name)
        })
        .on_submit(FileViewerMsg::SubmitKanbanColumn(path.clone()))
        .padding([6, 8])
        .width(Length::Fixed(170.0));
    let new_label = text_input(labels::KANBAN_LABEL_NEW, &document.new_label_name)
        .on_input({
            let path = path.clone();
            move |name| FileViewerMsg::SetKanbanLabelDraft(path.clone(), name)
        })
        .on_submit(FileViewerMsg::SubmitKanbanLabel(path.clone()))
        .padding([6, 8])
        .width(Length::Fixed(150.0));
    let mut label_controls = row![
        new_label,
        button(text(labels::KANBAN_LABEL_ADD))
            .on_press(FileViewerMsg::SubmitKanbanLabel(path.clone()))
    ]
    .spacing(4);
    for label in document.all_labels() {
        label_controls = label_controls.push(
            button(text(label.clone()).color(label_color(document, &label))).on_press(
                FileViewerMsg::CycleKanbanLabelColor(path.clone(), label.clone()),
            ),
        );
        label_controls = label_controls.push(
            button(text(labels::KANBAN_LABEL_DELETE))
                .on_press(FileViewerMsg::DeleteKanbanLabel(path.clone(), label)),
        );
    }
    let title = document
        .title
        .clone()
        .or_else(|| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    let mut columns = row![]
        .spacing(12)
        .padding(16)
        .align_y(iced::Alignment::Start);
    for (column_index, board_column) in document.columns.iter().enumerate() {
        let name = document
            .column_name_drafts
            .get(&column_index)
            .unwrap_or(&board_column.name);
        let rename = text_input(labels::KANBAN_RENAME_COLUMN, name)
            .on_input({
                let path = path.clone();
                move |name| {
                    FileViewerMsg::SetKanbanColumnNameDraft(path.clone(), column_index, name)
                }
            })
            .on_submit(FileViewerMsg::SubmitKanbanColumnRename(
                path.clone(),
                column_index,
            ))
            .padding([4, 6]);
        let mut cards = column![
            rename,
            button(text(labels::KANBAN_DELETE_COLUMN)).on_press_maybe(
                board_column
                    .cards
                    .is_empty()
                    .then_some(FileViewerMsg::DeleteKanbanColumn(
                        path.clone(),
                        column_index,
                        false
                    ))
            ),
            button(text(labels::KANBAN_DELETE_COLUMN_MOVE)).on_press_maybe(
                (!board_column.cards.is_empty()).then_some(FileViewerMsg::DeleteKanbanColumn(
                    path.clone(),
                    column_index,
                    true
                ))
            ),
            if board_column.cards.is_empty() {
                text(labels::KANBAN_EMPTY_COLUMN)
            } else {
                text("")
            },
        ]
        .spacing(8);
        for (card_index, card) in board_column.cards.iter().enumerate() {
            if !query.is_empty()
                && !card.title.to_lowercase().contains(&query)
                && !card
                    .labels
                    .iter()
                    .any(|label| label.to_lowercase().contains(&query))
            {
                continue;
            }
            let card_title = document
                .card_title_drafts
                .get(&card.start_line)
                .cloned()
                .unwrap_or_else(|| card.title.clone());
            let mut card_view = column![text_input(labels::KANBAN_CARD_TITLE, &card_title)
                .on_input({
                    let path = path.clone();
                    let line = card.start_line;
                    move |value| FileViewerMsg::SetKanbanCardTitleDraft(path.clone(), line, value)
                })
                .on_submit(FileViewerMsg::SubmitKanbanCardTitle(
                    path.clone(),
                    card.start_line
                ))
                .padding([4, 6])]
            .spacing(5);
            if !card.labels.is_empty() {
                card_view = card_view.push(
                    text(card.labels.join(" · "))
                        .size(crate::tokens::TypeRole::Px11.size())
                        .color(theme::palette().text3),
                );
            }
            if !card.blocked_by.is_empty() {
                card_view = card_view.push(
                    text(format!(
                        "{}: {}",
                        labels::KANBAN_BLOCKED_BY,
                        card.blocked_by.join(", ")
                    ))
                    .size(crate::tokens::TypeRole::Px11.size())
                    .color(theme::palette().text3),
                );
            }
            for (comment_index, comment) in card.comments.iter().enumerate() {
                let edited = document
                    .comment_edit_drafts
                    .get(&(card.start_line, comment_index))
                    .cloned()
                    .unwrap_or_else(|| comment.text.clone());
                card_view = card_view.push(
                    row![
                        text_input(labels::KANBAN_COMMENT_EDIT, &edited)
                            .on_input({
                                let path = path.clone();
                                let line = card.start_line;
                                move |value| {
                                    FileViewerMsg::SetKanbanCommentEdit(
                                        path.clone(),
                                        line,
                                        comment_index,
                                        value,
                                    )
                                }
                            })
                            .on_submit(FileViewerMsg::SaveKanbanCommentEdit(
                                path.clone(),
                                card.start_line,
                                comment_index
                            ))
                            .padding([4, 6]),
                        button(text(labels::KANBAN_COMMENT_DELETE)).on_press(
                            FileViewerMsg::DeleteKanbanComment(
                                path.clone(),
                                card.start_line,
                                comment_index
                            )
                        ),
                    ]
                    .spacing(4),
                );
            }
            let dependencies = document
                .card_dependency_drafts
                .get(&card.start_line)
                .cloned()
                .unwrap_or_else(|| card.blocked_by.join(", "));
            card_view = card_view.push(
                text_input(labels::KANBAN_DEPENDENCIES, &dependencies)
                    .on_input({
                        let path = path.clone();
                        let line = card.start_line;
                        move |value| {
                            FileViewerMsg::SetKanbanDependencyDraft(path.clone(), line, value)
                        }
                    })
                    .on_submit(FileViewerMsg::SubmitKanbanDependencies(
                        path.clone(),
                        card.start_line,
                    ))
                    .padding([4, 6]),
            );
            for label in document.all_labels() {
                let selected = card.labels.contains(&label);
                card_view = card_view.push(
                    button(text(format!(
                        "{} {label}",
                        if selected {
                            labels::KANBAN_LABEL_SELECTED
                        } else {
                            labels::KANBAN_LABEL_UNSELECTED
                        }
                    )))
                    .on_press(FileViewerMsg::ToggleKanbanLabel(
                        path.clone(),
                        card.start_line,
                        label,
                    )),
                );
            }
            let comment = document
                .card_comment_drafts
                .get(&card.start_line)
                .cloned()
                .unwrap_or_default();
            card_view = card_view.push(
                row![
                    text_input(labels::KANBAN_COMMENT_PLACEHOLDER, &comment)
                        .on_input({
                            let path = path.clone();
                            let line = card.start_line;
                            move |value| {
                                FileViewerMsg::SetKanbanCommentDraft(path.clone(), line, value)
                            }
                        })
                        .on_submit(FileViewerMsg::SubmitKanbanComment(
                            path.clone(),
                            card.start_line
                        ))
                        .padding([4, 6]),
                    button(text(labels::KANBAN_REORDER)).on_press(FileViewerMsg::BeginKanbanDrag(
                        path.clone(),
                        card.start_line
                    )),
                ]
                .spacing(4),
            );
            let body = container(card_view)
                .padding(9)
                .width(Fill)
                .style(|_| container::Style {
                    background: Some(theme::palette().panel2.into()),
                    border: iced::Border {
                        color: theme::palette().border,
                        width: 1.0,
                        radius: crate::tokens::Radius::Px7.px().into(),
                    },
                    ..Default::default()
                });
            let target_path = path.clone();
            let mut target = mouse_area(body).on_release(FileViewerMsg::DropKanbanCard(
                target_path,
                column_index,
                card_index,
            ));
            if document.dragging_card == Some(card.start_line) {
                target = target.interaction(iced::mouse::Interaction::Grabbing);
            }
            cards = cards.push(target);
        }
        let draft = document
            .new_card_titles
            .get(&column_index)
            .map(String::as_str)
            .unwrap_or_default();
        cards = cards.push(
            text_input(labels::KANBAN_NEW_CARD, draft)
                .on_input({
                    let path = path.clone();
                    move |title| {
                        FileViewerMsg::SetKanbanCardDraft(path.clone(), column_index, title)
                    }
                })
                .on_submit(FileViewerMsg::SubmitKanbanCard(path.clone(), column_index))
                .padding([6, 8]),
        );
        let column_body = container(scrollable(cards).height(Fill))
            .padding(10)
            .width(Length::Fixed(260.0))
            .height(Fill)
            .style(|_| container::Style {
                background: Some(theme::palette().panel.into()),
                border: iced::Border {
                    color: theme::palette().border,
                    width: 1.0,
                    radius: crate::tokens::Radius::Px8.px().into(),
                },
                ..Default::default()
            });
        let drop_path = path.clone();
        columns = columns.push(
            mouse_area(column_body).on_release(FileViewerMsg::DropKanbanCard(
                drop_path,
                column_index,
                usize::MAX,
            )),
        );
    }
    let board = column![
        text(title).size(crate::tokens::TypeRole::Px16.size()),
        row![
            filter,
            add_column,
            button(text(labels::KANBAN_VIEW_BOARD))
                .on_press(FileViewerMsg::SetKanbanListView(path.clone(), false)),
            button(text(labels::KANBAN_VIEW_LIST))
                .on_press(FileViewerMsg::SetKanbanListView(path.clone(), true)),
            button(text(labels::KANBAN_CANCEL_DRAG))
                .on_press(FileViewerMsg::CancelKanbanDrag(path.clone())),
        ]
        .spacing(7),
        scrollable(label_controls).direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::default()
        )),
        scrollable(columns)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::default()
            ))
            .width(Fill)
            .height(Fill)
    ]
    .spacing(8)
    .padding([8, 12])
    .width(Fill)
    .height(Fill);
    let dragging = document.dragging_card.and_then(|line| {
        document
            .columns
            .iter()
            .flat_map(|column| column.cards.iter())
            .find(|card| card.start_line == line)
    });
    let content: Element<'static, FileViewerMsg> =
        if let (Some(card), Some((x, y))) = (dragging, document.drag_cursor) {
            let ghost = container(text(card.title.clone()).size(crate::tokens::TypeRole::Px13.size()))
                .padding(8)
                .style(|_| container::Style {
                    background: Some(theme::palette().panel2.into()),
                    border: iced::Border {
                        color: theme::palette().accent,
                        width: 1.0,
                        radius: crate::tokens::Radius::Px7.px().into(),
                    },
                    ..Default::default()
                });
            stack![
                board,
                container(column![
                    space().height(Length::Fixed(y.max(0.0))),
                    row![space().width(Length::Fixed(x.max(0.0))), ghost]
                ])
                .width(Fill)
                .height(Fill)
            ]
            .into()
        } else {
            board.into()
        };
    let move_path = path.clone();
    mouse_area(content)
        .on_move(move |point| FileViewerMsg::MoveKanbanDrag(move_path.clone(), point))
        .on_release(FileViewerMsg::CancelKanbanDrag(path))
        .into()
}

fn label_color(document: &KanbanDocument, label: &str) -> iced::Color {
    match document
        .label_colors
        .iter()
        .find(|(name, _)| name == label)
        .map(|(_, color)| color)
    {
        Some(crate::document_viewers::LabelColor::Orange) => theme::palette().git_conflict,
        Some(crate::document_viewers::LabelColor::Purple) => theme::palette().edited,
        Some(crate::document_viewers::LabelColor::Red) => theme::palette().error,
        Some(crate::document_viewers::LabelColor::Green) => theme::palette().online,
        Some(crate::document_viewers::LabelColor::Amber) => theme::palette().warn,
        Some(crate::document_viewers::LabelColor::Blue) => theme::palette().git_untracked,
        _ => theme::palette().text3,
    }
}

fn kanban_list_body(path: &Path, document: &KanbanDocument) -> Element<'static, FileViewerMsg> {
    let path = path.to_path_buf();
    let query = document.filter.trim().to_lowercase();
    let mut rows = column![].spacing(5);
    for (column_index, board_column) in document.columns.iter().enumerate() {
        for card in &board_column.cards {
            if !query.is_empty()
                && !card.title.to_lowercase().contains(&query)
                && !card
                    .labels
                    .iter()
                    .any(|label| label.to_lowercase().contains(&query))
            {
                continue;
            }
            let mut actions = row![].spacing(4);
            if column_index > 0 {
                actions = actions.push(button(text(labels::KANBAN_MOVE_LEFT)).on_press(
                    FileViewerMsg::MoveKanbanCard(
                        path.clone(),
                        card.start_line,
                        column_index.saturating_sub(1),
                    ),
                ));
            }
            if column_index.saturating_add(1) < document.columns.len() {
                actions = actions.push(button(text(labels::KANBAN_MOVE_RIGHT)).on_press(
                    FileViewerMsg::MoveKanbanCard(
                        path.clone(),
                        card.start_line,
                        column_index.saturating_add(1),
                    ),
                ));
            }
            rows = rows.push(
                container(
                    row![
                        text(card.title.clone()).width(Fill),
                        text(board_column.name.clone())
                            .size(crate::tokens::TypeRole::Px11.size())
                            .color(theme::palette().text3),
                        actions
                    ]
                    .spacing(10)
                    .align_y(iced::Alignment::Center),
                )
                .padding([8, 10])
                .width(Fill),
            );
        }
    }
    column![
        text_input(labels::KANBAN_FILTER, &document.filter).on_input({
            let path = path.clone();
            move |query| FileViewerMsg::SetKanbanFilter(path.clone(), query)
        }),
        row![
            button(text(labels::KANBAN_VIEW_BOARD))
                .on_press(FileViewerMsg::SetKanbanListView(path.clone(), false)),
            button(text(labels::KANBAN_VIEW_LIST))
                .on_press(FileViewerMsg::SetKanbanListView(path, true))
        ]
        .spacing(8),
        scrollable(rows).height(Fill)
    ]
    .spacing(8)
    .padding([8, 12])
    .width(Fill)
    .height(Fill)
    .into()
}

pub fn notebook_body<'a>(document: &'a NotebookDocument) -> Element<'a, FileViewerMsg> {
    let directory = document.directory.clone();
    let mut notes = column![].spacing(4).padding(10);
    notes = notes.push(
        button(text(labels::NOTEBOOK_RELOAD))
            .on_press(FileViewerMsg::ReloadNotebook(directory.clone())),
    );
    notes = notes.push(
        text_input(labels::NOTEBOOK_SEARCH, &document.query)
            .on_input({
                let directory = directory.clone();
                move |query| FileViewerMsg::SetNotebookQuery(directory.clone(), query)
            })
            .padding([6, 8]),
    );
    notes =
        notes.push(
            row![
                button(text(labels::NOTEBOOK_SORT_UPDATED)).on_press(
                    FileViewerMsg::SetNotebookSort(directory.clone(), NotebookSort::Updated)
                ),
                button(text(labels::NOTEBOOK_SORT_CREATED)).on_press(
                    FileViewerMsg::SetNotebookSort(directory.clone(), NotebookSort::Created)
                ),
                button(text(labels::NOTEBOOK_SORT_TITLE)).on_press(FileViewerMsg::SetNotebookSort(
                    directory.clone(),
                    NotebookSort::Title
                ))
            ]
            .spacing(3),
        );
    let mut tag_filters = row![button(text(labels::NOTEBOOK_ALL_TAGS))
        .on_press(FileViewerMsg::SetNotebookTagFilter(directory.clone(), None))]
    .spacing(3);
    for tag in document.all_tags() {
        let selected = document.selected_tag.as_ref() == Some(&tag);
        tag_filters = tag_filters.push(
            button(text(tag.clone()))
                .on_press(FileViewerMsg::SetNotebookTagFilter(
                    directory.clone(),
                    Some(tag),
                ))
                .style(move |_, _| button::Style {
                    background: selected.then_some(theme::palette().panel2.into()),
                    ..Default::default()
                }),
        );
    }
    notes = notes.push(
        scrollable(tag_filters).direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::default(),
        )),
    );
    notes = notes.push(
        button(text(labels::NOTEBOOK_NEW_NOTE))
            .width(Fill)
            .on_press(FileViewerMsg::AddNotebookNote(directory.clone())),
    );
    for (tag, grouped_notes) in document.grouped_notes() {
        let collapsed = document.collapsed_tags.contains(&tag);
        notes = notes.push(
            button(text(tag.clone()).size(crate::tokens::TypeRole::Px12.size()))
                .width(Fill)
                .on_press(FileViewerMsg::ToggleNotebookTagGroup(
                    directory.clone(),
                    tag.clone(),
                ))
                .style(|_, _| button::Style {
                    background: Some(theme::palette().panel.into()),
                    ..Default::default()
                }),
        );
        if !collapsed {
            for note in grouped_notes {
                let selected = document.selected_path.as_ref() == Some(&note.path);
                let card = column![
                    text(note.title.clone())
                        .size(crate::tokens::TypeRole::Px13.size())
                        .color(theme::palette().text),
                    text(note.tags.join(" · "))
                        .size(crate::tokens::TypeRole::Px10.size())
                        .color(theme::palette().text3)
                ]
                .spacing(2);
                notes = notes.push(
                    button(card)
                        .width(Fill)
                        .padding([6, 8])
                        .on_press(FileViewerMsg::SelectNotebookNote(
                            directory.clone(),
                            note.path.clone(),
                        ))
                        .style(move |_, _| button::Style {
                            background: selected.then_some(theme::palette().panel2.into()),
                            ..Default::default()
                        }),
                );
            }
        }
    }
    let editor: Element<'_, FileViewerMsg> = document
        .selected_path
        .as_ref()
        .and_then(|path| document.notes.iter().find(|note| &note.path == path))
        .map(|note| {
            let note_path = note.path.clone();
            let title_value = document.title_draft.as_deref().unwrap_or(&note.title);
            let title = text_input(labels::NOTEBOOK_RENAME_PLACEHOLDER, title_value)
                .on_input({
                    let directory = directory.clone();
                    move |title| FileViewerMsg::SetNotebookTitleDraft(directory.clone(), title)
                })
                .on_submit(FileViewerMsg::SubmitNotebookTitle(
                    directory.clone(),
                    note_path.clone(),
                ))
                .padding([5, 8]);
            let tags_default = note.tags.join(", ");
            let tags_value = document.tags_draft.as_deref().unwrap_or(&tags_default);
            let tags = text_input(labels::NOTEBOOK_TAGS_PLACEHOLDER, tags_value)
                .on_input({
                    let directory = directory.clone();
                    move |tags| FileViewerMsg::SetNotebookTagsDraft(directory.clone(), tags)
                })
                .on_submit(FileViewerMsg::SubmitNotebookTags(
                    directory.clone(),
                    note_path.clone(),
                ))
                .padding([4, 6]);
            let mut backlinks = row![text(labels::NOTEBOOK_BACKLINKS)
                .size(crate::tokens::TypeRole::Px11.size())
                .color(theme::palette().text3)]
            .spacing(5);
            for backlink in document.backlinks(&note.title) {
                backlinks = backlinks.push(
                    button(text(backlink.title.clone()).size(crate::tokens::TypeRole::Px11.size()))
                        .padding([2, 5])
                        .on_press(FileViewerMsg::SelectNotebookNote(
                            directory.clone(),
                            backlink.path.clone(),
                        )),
                );
            }
            let formatting = row![
                format_button(
                    labels::NOTEBOOK_BOLD,
                    "wrap:**",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_ITALIC,
                    "wrap:_",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_STRIKE,
                    "wrap:~~",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_HEADING,
                    "prefix:# ",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_HEADING_2,
                    "prefix:## ",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_HEADING_3,
                    "prefix:### ",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_BULLET,
                    "prefix:- ",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_NUMBERED,
                    "numbered",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_CHECKLIST,
                    "prefix:- [ ] ",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_QUOTE,
                    "prefix:> ",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_CODE,
                    "wrap:`",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_CODE_BLOCK,
                    "```\n\n```\n",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_LINK,
                    "link",
                    directory.clone(),
                    note_path.clone()
                ),
                format_button(
                    labels::NOTEBOOK_NOTE_LINK,
                    "note-link",
                    directory.clone(),
                    note_path.clone()
                ),
                button(text(labels::NOTEBOOK_IMAGE)).on_press(FileViewerMsg::NotebookPickImage(
                    directory.clone(),
                    note_path.clone()
                )),
                format_button(
                    labels::NOTEBOOK_RULE,
                    "---\n",
                    directory.clone(),
                    note_path.clone()
                ),
            ]
            .spacing(3);
            let editor = text_editor(&document.editor)
                .key_binding({
                    let directory = directory.clone();
                    move |press| {
                        if press.modifiers.command() {
                            return match press.key.as_ref() {
                                iced::keyboard::Key::Character(value)
                                    if value.eq_ignore_ascii_case("b") =>
                                {
                                    Some(text_editor::Binding::Custom(
                                        FileViewerMsg::NotebookShortcut(
                                            directory.clone(),
                                            "bold".to_owned(),
                                        ),
                                    ))
                                }
                                iced::keyboard::Key::Character(value)
                                    if value.eq_ignore_ascii_case("i") =>
                                {
                                    Some(text_editor::Binding::Custom(
                                        FileViewerMsg::NotebookShortcut(
                                            directory.clone(),
                                            "italic".to_owned(),
                                        ),
                                    ))
                                }
                                iced::keyboard::Key::Character(value)
                                    if value.eq_ignore_ascii_case("e") =>
                                {
                                    Some(text_editor::Binding::Custom(
                                        FileViewerMsg::NotebookShortcut(
                                            directory.clone(),
                                            "code".to_owned(),
                                        ),
                                    ))
                                }
                                iced::keyboard::Key::Character(value)
                                    if value.eq_ignore_ascii_case("k") =>
                                {
                                    Some(text_editor::Binding::Custom(
                                        FileViewerMsg::NotebookShortcut(
                                            directory.clone(),
                                            "link".to_owned(),
                                        ),
                                    ))
                                }
                                iced::keyboard::Key::Character(value)
                                    if value.eq_ignore_ascii_case("s") =>
                                {
                                    Some(text_editor::Binding::Custom(
                                        FileViewerMsg::NotebookShortcut(
                                            directory.clone(),
                                            "save".to_owned(),
                                        ),
                                    ))
                                }
                                _ => None,
                            };
                        }
                        None
                    }
                })
                .on_action({
                    let directory = directory.clone();
                    let path = note_path.clone();
                    move |action| {
                        FileViewerMsg::EditNotebook(directory.clone(), path.clone(), action)
                    }
                })
                .padding(12)
                .size(crate::tokens::TypeRole::Px13.size())
                .height(Fill);
            column![
                row![
                    button(text(if document.sidebar_collapsed {
                        labels::NOTEBOOK_SHOW_LIST
                    } else {
                        labels::NOTEBOOK_HIDE_LIST
                    }))
                    .on_press(FileViewerMsg::ToggleNotebookSidebar(directory.clone())),
                    title
                ]
                .spacing(5),
                text(format!("{}:", labels::NOTEBOOK_TAGS))
                    .size(crate::tokens::TypeRole::Px11.size())
                    .color(theme::palette().text3),
                tags,
                backlinks,
                scrollable(formatting).direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::default()
                )),
                editor,
                button(text(
                    if document.pending_delete.as_ref() == Some(&note_path) {
                        labels::NOTEBOOK_DELETE_CONFIRM
                    } else {
                        labels::NOTEBOOK_DELETE_NOTE
                    }
                ))
                .on_press(FileViewerMsg::DeleteNotebookNote(
                    directory.clone(),
                    note_path
                ))
            ]
            .spacing(8)
            .into()
        })
        .unwrap_or_else(|| {
            container(
                text(if document.notes.is_empty() {
                    labels::NOTEBOOK_EMPTY
                } else {
                    labels::NOTEBOOK_SELECT
                })
                .color(theme::palette().text3),
            )
            .center_x(Fill)
            .center_y(Fill)
            .into()
        });
    if document.sidebar_collapsed {
        container(editor).width(Fill).height(Fill).into()
    } else {
        row![
            container(scrollable(notes).height(Fill)).width(Length::Fixed(240.0)),
            crate::panel_widgets::hairline_v(),
            container(editor).width(Fill).height(Fill)
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }
}

fn format_button(
    label: &'static str,
    operation: &'static str,
    directory: std::path::PathBuf,
    path: std::path::PathBuf,
) -> iced::widget::Button<'static, FileViewerMsg> {
    button(text(label)).on_press(FileViewerMsg::FormatNotebook(
        directory,
        path,
        operation.to_owned(),
    ))
}

pub fn panel_body(
    path: &Path,
    document: &crate::panel_viewers::PanelDocument,
) -> Element<'static, FileViewerMsg> {
    let path = path.to_path_buf();
    let preview = document.static_text();
    let title = document
        .title
        .as_deref()
        .filter(|title| preview.lines().next() != Some(*title));
    column![
        text(labels::PANEL_UNAVAILABLE)
            .size(crate::tokens::TypeRole::Px13.size())
            .color(theme::palette().text3),
        row![
            button(text(labels::PANEL_OPEN_BROWSER).wrapping(iced::widget::text::Wrapping::None))
                .clip(true)
                .on_press(FileViewerMsg::OpenPanelInBrowser(path.clone())),
            button(text(labels::PANEL_OPEN_HTML).wrapping(iced::widget::text::Wrapping::None))
                .clip(true)
                .on_press(FileViewerMsg::ToggleSource(path))
        ]
        .spacing(8)
        .wrap(),
        if let Some(title) = title {
            text(title.to_owned())
        } else {
            text("")
        },
        text(format!(
            "{}: {}",
            labels::PANEL_CWD,
            document.cwd.as_deref().unwrap_or(".")
        ))
        .size(crate::tokens::TypeRole::Px11.size())
        .color(theme::palette().text3),
        text(format!(
            "{}: {}",
            labels::PANEL_RELOAD,
            if document.reload {
                labels::VIEWER_YES
            } else {
                labels::VIEWER_NO
            }
        ))
        .size(crate::tokens::TypeRole::Px11.size())
        .color(theme::palette().text3),
        text(labels::PANEL_STATIC_PREVIEW)
            .size(crate::tokens::TypeRole::Px12.size())
            .color(theme::palette().text3),
        scrollable(text(preview).size(crate::tokens::TypeRole::Px14.size())).height(Fill),
        text(labels::PANEL_WEBVIEW_LIMIT)
            .size(crate::tokens::TypeRole::Px12.size())
            .color(theme::palette().text3),
    ]
    .spacing(12)
    .padding(20)
    .into()
}
