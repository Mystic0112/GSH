//! Viewer HTTP para arquivos `.http` e `.rest` no pane central.

use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Length};
use std::path::PathBuf;

use crate::{http_workbench::{Document, Response}, labels, theme};

#[derive(Debug, Clone)]
pub enum Message { Send(PathBuf, usize), Finished(PathBuf, Result<Response, String>) }

pub fn view(path: PathBuf, source: String, response: Option<Response>, error: Option<String>, busy: bool) -> (Element<'static, Message>, Element<'static, Message>) {
    let document = Document::parse(&source);
    let mut content = column![
        row![text(path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())).size(13), iced::widget::Space::new().width(Fill), text(labels::HTTP_REQUESTS).size(11)].align_y(Alignment::Center).spacing(8),
    ].spacing(8).padding(12);
    if document.requests.is_empty() {
        content = content.push(text(labels::HTTP_NO_REQUESTS).size(12).color(theme::palette().text3));
    } else {
        for (index, request) in document.requests.iter().enumerate() {
            content = content.push(row![
                text(request.label()).size(12).font(theme::FONT_MONO).width(Fill),
                if busy { button(text(labels::HTTP_SENDING).size(11)).padding([5, 10]) } else { button(text(labels::HTTP_SEND).size(11)).padding([5, 10]).on_press(Message::Send(path.clone(), index)) }
            ].spacing(10).align_y(Alignment::Center));
        }
    }
    let controls = container(scrollable(content)).width(Fill).into();
    let mut response_view = column![text(labels::HTTP_RESPONSE).size(12)].spacing(5).padding(10);
    if let Some(error) = error { response_view = response_view.push(text(error).size(11).color(theme::palette().error)); }
    if let Some(response) = response {
        response_view = response_view.push(text(format!("{} {} · {} B · {} ms", response.status, response.reason, response.size, response.elapsed.as_millis())).size(11));
        response_view = response_view.push(text(labels::HTTP_HEADERS).size(10).color(theme::palette().text3));
        for header in response.headers {
            response_view = response_view.push(text(format!("{}: {}", header.name, header.value)).size(10).font(theme::FONT_MONO));
        }
        response_view = response_view.push(text(labels::HTTP_BODY).size(10).color(theme::palette().text3));
        let body = serde_json::from_str::<serde_json::Value>(&response.body).and_then(|value| serde_json::to_string_pretty(&value)).map_or_else(|_| response.body.clone(), |formatted| formatted);
        if response.truncated { response_view = response_view.push(text(labels::HTTP_TRUNCATED).size(10).color(theme::palette().warn)); }
        let body = if body.is_empty() { labels::HTTP_BODY_EMPTY.to_owned() } else { body };
        response_view = response_view.push(container(scrollable(text(body).size(11).font(theme::FONT_MONO)).height(Length::Fixed(110.0))).padding(8));
    }
    (controls, container(scrollable(response_view).height(Fill)).width(Fill).height(Length::Fixed(210.0)).into())
}
