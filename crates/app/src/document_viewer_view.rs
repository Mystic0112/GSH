//! Controles dos viewers de documentos especializados.

use std::path::Path;

use iced::widget::{button, column, container, row, scrollable, text, text_editor, text_input};
use iced::{Element, Fill, Length};

use crate::file_viewer::FileViewerMsg;
use crate::{labels, theme};

pub fn kanban_body(path: &Path, document: &crate::document_viewers::KanbanDocument) -> Element<'static, FileViewerMsg> {
    if document.columns.is_empty() {
        return container(text(labels::KANBAN_NO_COLUMNS).color(theme::palette().text3))
            .padding(24).center_x(Fill).center_y(Fill).into();
    }
    if document.list_view { return kanban_list_body(path, document); }
    let path = path.to_path_buf();
    let query = document.filter.trim().to_lowercase();
    let filter = text_input(labels::KANBAN_FILTER, &document.filter)
        .on_input({ let path = path.to_path_buf(); move |query| FileViewerMsg::SetKanbanFilter(path.clone(), query) })
        .padding([6, 8]).width(Length::Fixed(260.0));
    let add_column = text_input(labels::KANBAN_NEW_COLUMN, &document.new_column_name)
        .on_input({ let path = path.clone(); move |name| FileViewerMsg::SetKanbanColumnDraft(path.clone(), name) })
        .on_submit(FileViewerMsg::SubmitKanbanColumn(path.clone()))
        .padding([6, 8]).width(Length::Fixed(220.0));
    let title = document.title.clone().or_else(|| path.file_name().map(|name| name.to_string_lossy().into_owned())).unwrap_or_default();
    let mut columns = row![].spacing(12).padding(16).align_y(iced::Alignment::Start);
    for (column_index, board_column) in document.columns.iter().enumerate() {
        let mut cards = column![
            text(board_column.name.clone()).size(15),
            text(if board_column.cards.is_empty() { labels::KANBAN_EMPTY_COLUMN } else { "" }).size(12).color(theme::palette().text3),
        ].spacing(8);
        for card in &board_column.cards {
            if !query.is_empty() && !card.title.to_lowercase().contains(&query) && !card.labels.iter().any(|label| label.to_lowercase().contains(&query)) { continue; }
            let mut card_view = column![text(card.title.clone()).size(13)].spacing(4);
            if !card.labels.is_empty() {
                card_view = card_view.push(text(card.labels.join(" · ")).size(11).color(theme::palette().text3));
            }
            if !card.blocked_by.is_empty() || !card.comments.is_empty() {
                card_view = card_view.push(text(format!("{}{}", if card.blocked_by.is_empty() { String::new() } else { format!("{} {}", labels::KANBAN_BLOCKED_BY, card.blocked_by.join(", ")) }, if card.comments.is_empty() { String::new() } else { format!(" · {}: {}", labels::KANBAN_COMMENTS, card.comments.len()) })).size(11).color(theme::palette().text3));
            }
            for comment in &card.comments { card_view = card_view.push(text(comment.text.clone()).size(11).color(theme::palette().text3)); }
            let mut actions = row![].spacing(4);
            if column_index > 0 {
                actions = actions.push(button(text(labels::KANBAN_MOVE_LEFT)).padding([2, 8]).on_press(FileViewerMsg::MoveKanbanCard(path.clone(), card.start_line, column_index - 1)));
            }
            if column_index + 1 < document.columns.len() {
                actions = actions.push(button(text(labels::KANBAN_MOVE_RIGHT)).padding([2, 8]).on_press(FileViewerMsg::MoveKanbanCard(path.clone(), card.start_line, column_index + 1)));
            }
            card_view = card_view.push(actions);
            cards = cards.push(container(card_view).padding(10).width(Fill).style(|_| container::Style {
                background: Some(theme::palette().panel2.into()),
                border: iced::Border { color: theme::palette().border, width: 1.0, radius: 7.0.into() },
                ..Default::default()
            }));
        }
        let card_draft = document.new_card_titles.get(&column_index).map(String::as_str).unwrap_or_default();
        let add_card = text_input(labels::KANBAN_NEW_CARD, card_draft)
            .on_input({ let path = path.clone(); move |title| FileViewerMsg::SetKanbanCardDraft(path.clone(), column_index, title) })
            .on_submit(FileViewerMsg::SubmitKanbanCard(path.clone(), column_index))
            .padding([6, 8]);
        cards = cards.push(add_card);
        columns = columns.push(container(scrollable(cards).height(Fill)).padding(10).width(Length::Fixed(260.0)).height(Fill).style(|_| container::Style {
            background: Some(theme::palette().panel.into()),
            border: iced::Border { color: theme::palette().border, width: 1.0, radius: 8.0.into() },
            ..Default::default()
        }));
    }
    column![text(title).size(16), row![filter, add_column, button(text(labels::KANBAN_VIEW_BOARD)).on_press(FileViewerMsg::SetKanbanListView(path.clone(), false)), button(text(labels::KANBAN_VIEW_LIST)).on_press(FileViewerMsg::SetKanbanListView(path.clone(), true))].spacing(8), scrollable(columns).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::default())).width(Fill).height(Fill)]
        .spacing(8).padding([8, 12]).width(Fill).height(Fill).into()
}

fn kanban_list_body(path: &Path, document: &crate::document_viewers::KanbanDocument) -> Element<'static, FileViewerMsg> {
    let path = path.to_path_buf();
    let query = document.filter.trim().to_lowercase();
    let filter = text_input(labels::KANBAN_FILTER, &document.filter)
        .on_input({ let path = path.clone(); move |query| FileViewerMsg::SetKanbanFilter(path.clone(), query) }).padding([6, 8]);
    let title = document.title.clone().or_else(|| path.file_name().map(|name| name.to_string_lossy().into_owned())).unwrap_or_default();
    let mut rows = column![].spacing(5);
    for (column_index, board_column) in document.columns.iter().enumerate() {
        for card in &board_column.cards {
            if !query.is_empty() && !card.title.to_lowercase().contains(&query) && !card.labels.iter().any(|label| label.to_lowercase().contains(&query)) { continue; }
            let mut actions = row![].spacing(4);
            if column_index > 0 { actions = actions.push(button(text(labels::KANBAN_MOVE_LEFT)).on_press(FileViewerMsg::MoveKanbanCard(path.clone(), card.start_line, column_index - 1))); }
            if column_index + 1 < document.columns.len() { actions = actions.push(button(text(labels::KANBAN_MOVE_RIGHT)).on_press(FileViewerMsg::MoveKanbanCard(path.clone(), card.start_line, column_index + 1))); }
            let detail = format!("{} · {}{}", board_column.name, card.labels.join(" · "), if card.blocked_by.is_empty() { String::new() } else { format!(" · {} {}", labels::KANBAN_BLOCKED_BY, card.blocked_by.join(", ")) });
            rows = rows.push(container(row![text(card.title.clone()).width(Fill), text(detail).size(11).color(theme::palette().text3), actions].spacing(10).align_y(iced::Alignment::Center))
                .padding([8, 10]).width(Fill).style(|_| container::Style { background: Some(theme::palette().panel2.into()), border: iced::Border { color: theme::palette().border, width: 1.0, radius: 6.0.into() }, ..Default::default() }));
        }
    }
    column![text(title).size(16), row![filter, button(text(labels::KANBAN_VIEW_BOARD)).on_press(FileViewerMsg::SetKanbanListView(path.clone(), false)), button(text(labels::KANBAN_VIEW_LIST)).on_press(FileViewerMsg::SetKanbanListView(path, true))].spacing(8), scrollable(rows).height(Fill)]
        .spacing(8).padding([8, 12]).width(Fill).height(Fill).into()
}

pub fn notebook_body<'a>(document: &'a crate::document_viewers::NotebookDocument) -> Element<'a, FileViewerMsg> {
    let directory = document.directory.clone();
    let mut notes = column![].spacing(4).padding(10);
    let query = document.query.trim().to_lowercase();
    let visible_notes = document.notes.iter().filter(|note| query.is_empty() || note.title.to_lowercase().contains(&query) || note.body.to_lowercase().contains(&query) || note.tags.iter().any(|tag| tag.contains(&query))).collect::<Vec<_>>();
    notes = notes.push(text_input(labels::NOTEBOOK_SEARCH, &document.query)
        .on_input({ let directory = directory.clone(); move |query| FileViewerMsg::SetNotebookQuery(directory.clone(), query) }).padding([6, 8]));
    notes = notes.push(button(text(labels::NOTEBOOK_NEW_NOTE)).width(Fill).on_press(FileViewerMsg::AddNotebookNote(directory.clone())));
    for note in visible_notes {
        let path = note.path.clone();
        let selected = document.selected_path.as_ref() == Some(&path);
        notes = notes.push(button(text(note.title.clone()).size(13).color(theme::palette().text))
            .width(Fill).padding([6, 8]).on_press(FileViewerMsg::SelectNotebookNote(directory.clone(), path))
            .style(move |_, _| button::Style { background: selected.then_some(theme::palette().panel2.into()), ..Default::default() }));
    }
    let editor = document.selected_path.as_ref()
        .and_then(|path| document.notes.iter().find(|note| &note.path == path))
        .map(|note| {
            let mut backlinks = row![text(labels::NOTEBOOK_BACKLINKS).size(11).color(theme::palette().text3)].spacing(5);
            for backlink in document.backlinks(&note.title) {
                backlinks = backlinks.push(button(text(backlink.title.clone()).size(11)).padding([2, 5])
                    .on_press(FileViewerMsg::SelectNotebookNote(directory.clone(), backlink.path.clone())));
            }
            let tags = note.tags.join(" · ");
            column![
                text(format!("{}: {tags}", labels::NOTEBOOK_TAGS)).size(11).color(theme::palette().text3),
                backlinks,
                row![
                    button(text(labels::NOTEBOOK_BOLD)).on_press(FileViewerMsg::FormatNotebook(directory.clone(), note.path.clone(), "**".to_owned())),
                    button(text(labels::NOTEBOOK_ITALIC)).on_press(FileViewerMsg::FormatNotebook(directory.clone(), note.path.clone(), "_".to_owned())),
                    button(text(labels::NOTEBOOK_HEADING)).on_press(FileViewerMsg::FormatNotebook(directory.clone(), note.path.clone(), "## ".to_owned())),
                    button(text(labels::NOTEBOOK_BULLET)).on_press(FileViewerMsg::FormatNotebook(directory.clone(), note.path.clone(), "- ".to_owned())),
                ].spacing(4),
                text_editor(&document.editor)
                    .on_action({ let directory = directory.clone(); let path = note.path.clone(); move |action| FileViewerMsg::EditNotebook(directory.clone(), path.clone(), action) })
                    .padding(12).size(13).width(Fill).height(Fill),
            ].spacing(8).into()
        })
        .unwrap_or_else(|| container(text(if document.notes.is_empty() { labels::NOTEBOOK_EMPTY } else { labels::NOTEBOOK_SELECT }).color(theme::palette().text3)).center_x(Fill).center_y(Fill).into());
    row![container(scrollable(notes).height(Fill)).width(Length::Fixed(220.0)), crate::pane_strip::hairline_v(), container(editor).width(Fill).height(Fill)]
        .width(Fill).height(Fill).into()
}

pub fn panel_body(path: &Path, document: &crate::document_viewers::PanelDocument) -> Element<'static, FileViewerMsg> {
    let path = path.to_path_buf();
    column![
        text(labels::PANEL_UNAVAILABLE).size(13).color(theme::palette().text3),
        row![
            button(text(labels::PANEL_OPEN_BROWSER)).on_press(FileViewerMsg::OpenPanelInBrowser(path.clone())),
            button(text(labels::PANEL_OPEN_HTML)).on_press(FileViewerMsg::ToggleSource(path)),
        ].spacing(8),
        text(labels::PANEL_STATIC_PREVIEW).size(12).color(theme::palette().text3),
        scrollable(text(document.static_text()).size(14)).height(Fill),
        text(labels::PANEL_WEBVIEW_LIMIT).size(12).color(theme::palette().text3),
    ].spacing(12).padding(20).into()
}
