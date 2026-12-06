//! Apresentação compartilhada de anexos no composer e na transcrição do chat.

use gsh_chat::{Attachment, AttachmentKind};
use iced::widget::image::Handle;
use iced::widget::{button, container, row, text};
use iced::{Alignment, Background, Border, Element, Length, Theme};
use std::{cell::RefCell, collections::VecDeque};

use crate::chat_pane::ChatMsg;
use crate::{labels, theme};

#[derive(Default)]
pub(crate) struct ImageCache(RefCell<VecDeque<Handle>>);

impl ImageCache {
    pub(crate) fn handle(&self, attachment: &Attachment) -> Option<Handle> {
        if attachment.kind != AttachmentKind::Image {
            return None;
        }
        let Some(bytes) = attachment.bytes.as_deref() else {
            return attachment.path.as_ref().map(Handle::from_path);
        };

        let mut cached = self.0.borrow_mut();
        let index = cached
            .iter()
            .position(|handle| matches!(handle, Handle::Bytes(_, data) if data.as_ref() == bytes));
        let handle = index
            .and_then(|index| cached.remove(index))
            .unwrap_or_else(|| Handle::from_bytes(bytes.to_vec()));
        cached.push_front(handle.clone());
        cached.truncate(16);
        Some(handle)
    }
}

pub fn view_pending_attachment(
    attachment: &gsh_chat::Attachment,
    index: usize,
    handle: Option<Handle>,
) -> Element<'_, ChatMsg> {
    if let Some(handle) = handle {
        let preview = iced::widget::image(handle)
            .width(Length::Fixed(64.0))
            .height(Length::Fixed(64.0))
            .content_fit(iced::ContentFit::Cover)
            .border_radius(8.0);
        return row![
            container(preview).style(|_: &Theme| container::Style {
                border: Border {
                    color: theme::palette().border2,
                    width: 1.0,
                    radius: crate::tokens::Radius::Px8.px().into(),
                },
                ..Default::default()
            }),
            button(
                text(labels::ICON_CLOSE)
                    .font(theme::FONT_ICON)
                    .size(crate::tokens::TypeRole::Px12.size())
            )
            .padding(3)
            .on_press(ChatMsg::RemoveAttachment(index))
            .style(theme::ghost_button)
        ]
        .spacing(3)
        .align_y(Alignment::Start)
        .into();
    }

    let icon = if attachment.kind == gsh_chat::AttachmentKind::Pdf {
        labels::ICON_PICTURE_AS_PDF
    } else {
        labels::ICON_DESCRIPTION
    };
    container(
        row![
            text(icon)
                .font(theme::FONT_ICON)
                .size(theme::SIZE_SECTION_HEADER)
                .color(theme::palette().text3),
            text(&attachment.name)
                .size(theme::SIZE_TAB)
                .color(theme::palette().text)
                .width(Length::Fixed(200.0)),
            button(
                text(labels::ICON_CLOSE)
                    .font(theme::FONT_ICON)
                    .size(crate::tokens::TypeRole::Px12.size())
            )
            .padding(2)
            .on_press(ChatMsg::RemoveAttachment(index))
            .style(theme::ghost_button),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([4, 6])
    .style(|_: &Theme| container::Style {
        background: Some(Background::Color(theme::palette().panel2)),
        border: Border {
            color: theme::palette().border,
            width: 1.0,
            radius: crate::tokens::Radius::Px6.px().into(),
        },
        ..Default::default()
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_image_handle_is_shared_by_content() {
        let cache = ImageCache::default();
        let mut attachment = Attachment::pasted_image(vec![1, 2, 3], "test.png".into());
        let first = cache.handle(&attachment).expect("imagem").id();
        assert_eq!(
            cache.handle(&attachment.clone()).map(|handle| handle.id()),
            Some(first)
        );
        attachment.bytes = Some(vec![3, 2, 1]);
        assert_ne!(
            cache.handle(&attachment).map(|handle| handle.id()),
            Some(first)
        );
    }
}
