//! Viewer HTTP para arquivos `.http` e `.rest` no pane central.

use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Length};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ResponseMode {
    #[default]
    Json,
    Headers,
    Text,
}

use crate::{
    http_workbench::{Document, Response},
    labels, theme,
};

#[derive(Debug, Clone)]
pub enum Message {
    Send(PathBuf, usize),
    SaveAs(PathBuf, String),
    Mode(PathBuf, ResponseMode),
    Finished(PathBuf, Result<Response, String>),
}

pub fn view(
    path: PathBuf,
    source: String,
    response: Option<Response>,
    error: Option<String>,
    busy: bool,
    mode: ResponseMode,
) -> (Element<'static, Message>, Element<'static, Message>) {
    let document = Document::parse(&source);
    let mut content = column![row![
        text(
            path.file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
        )
        .size(crate::tokens::TypeRole::Px13.size()),
        iced::widget::Space::new().width(Fill),
        text(labels::HTTP_REQUESTS).size(crate::tokens::TypeRole::Px11.size())
    ]
    .align_y(Alignment::Center)
    .spacing(8),]
    .spacing(8)
    .padding(12);
    content = content.push(
        button(text(labels::HTTP_SAVE_AS).size(crate::tokens::TypeRole::Px11.size()))
            .padding([5, 10])
            .on_press(Message::SaveAs(path.clone(), source.clone())),
    );
    if document.requests.is_empty() {
        content = content.push(
            text(labels::HTTP_NO_REQUESTS)
                .size(crate::tokens::TypeRole::Px12.size())
                .color(theme::palette().text3),
        );
    } else {
        for (index, request) in document.requests.iter().enumerate() {
            content = content.push(
                row![
                    text(request.label())
                        .size(crate::tokens::TypeRole::Px12.size())
                        .font(theme::FONT_MONO)
                        .width(Fill),
                    if busy {
                        button(
                            text(labels::HTTP_SENDING).size(crate::tokens::TypeRole::Px11.size()),
                        )
                        .padding([5, 10])
                    } else {
                        button(text(labels::HTTP_SEND).size(crate::tokens::TypeRole::Px11.size()))
                            .padding([5, 10])
                            .on_press(Message::Send(path.clone(), index))
                    }
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
    }
    let controls = container(scrollable(content)).width(Fill).into();
    let mut response_view =
        column![text(labels::HTTP_RESPONSE).size(crate::tokens::TypeRole::Px12.size())]
            .spacing(5)
            .padding(10);
    if let Some(error) = error {
        response_view = response_view.push(
            text(error)
                .size(crate::tokens::TypeRole::Px11.size())
                .color(theme::palette().error),
        );
    }
    if let Some(response) = response {
        response_view = response_view.push(
            text(format!(
                "{} {} · {} B · {} ms",
                response.status,
                response.reason,
                response.size,
                response.elapsed.as_millis()
            ))
            .size(crate::tokens::TypeRole::Px11.size()),
        );
        let toggles = row![
            mode_button(labels::HTTP_JSON, path.clone(), ResponseMode::Json, mode),
            mode_button(
                labels::HTTP_HEADERS,
                path.clone(),
                ResponseMode::Headers,
                mode
            ),
            mode_button(labels::HTTP_TEXT, path.clone(), ResponseMode::Text, mode),
        ]
        .spacing(4);
        response_view = response_view.push(toggles);
        let body = match mode {
            ResponseMode::Headers => response
                .headers
                .iter()
                .map(|header| format!("{}: {}", header.name, header.value))
                .collect::<Vec<_>>()
                .join("\n"),
            ResponseMode::Text => response.body.clone(),
            ResponseMode::Json => serde_json::from_str::<serde_json::Value>(&response.body)
                .and_then(|value| serde_json::to_string_pretty(&value))
                .unwrap_or_else(|_| response.body.clone()),
        };
        if response.truncated {
            response_view = response_view.push(
                text(labels::HTTP_TRUNCATED)
                    .size(crate::tokens::TypeRole::Px10.size())
                    .color(theme::palette().warn),
            );
        }
        let body = if body.is_empty() {
            labels::HTTP_BODY_EMPTY.to_owned()
        } else {
            body
        };
        response_view = response_view.push(
            container(
                scrollable(
                    text(body)
                        .size(crate::tokens::TypeRole::Px11.size())
                        .font(theme::FONT_MONO),
                )
                .height(Length::Fixed(110.0)),
            )
            .padding(8),
        );
    }
    (
        controls,
        container(scrollable(response_view).height(Fill))
            .width(Fill)
            .height(Length::Fixed(210.0))
            .into(),
    )
}

fn mode_button(
    label: &'static str,
    path: PathBuf,
    selected: ResponseMode,
    current: ResponseMode,
) -> Element<'static, Message> {
    button(
        text(label)
            .size(crate::tokens::TypeRole::Px10.size())
            .color(if selected == current {
                theme::palette().text
            } else {
                theme::palette().text3
            }),
    )
    .padding([3, 7])
    .on_press(Message::Mode(path, selected))
    .into()
}
