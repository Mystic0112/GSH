//! Liga o método de entrada do sistema (IME) ao terminal.
//!
//! No macOS, sem o IME ligado o winit nem tenta compor teclas mortas: manda o
//! `~` cru e depois o `a`, em vez de `ã`. Com o IME ligado ele compõe e entrega o
//! texto pronto como `Ime::Commit`, que este widget repassa ao terminal.
//! Teclas comuns, setas, Enter e Ctrl+letra continuam chegando como teclado.

use iced::advanced::input_method::{self, InputMethod};
use iced::advanced::layout::{self, Layout};
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{Clipboard, Shell, Widget};
use iced::{mouse, window, Element, Event, Length, Rectangle, Size, Vector};

pub struct ImeHost<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    /// Só o terminal que recebe o teclado pede o IME.
    enabled: bool,
    on_commit: Box<dyn Fn(String) -> Message + 'a>,
}

impl<'a, Message, Theme, Renderer> ImeHost<'a, Message, Theme, Renderer> {
    pub fn new(
        content: impl Into<Element<'a, Message, Theme, Renderer>>,
        enabled: bool,
        on_commit: impl Fn(String) -> Message + 'a,
    ) -> Self {
        Self {
            content: content.into(),
            enabled,
            on_commit: Box::new(on_commit),
        }
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for ImeHost<'_, Message, Theme, Renderer>
where
    Renderer: renderer::Renderer,
    Message: Clone,
{
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        if !self.enabled {
            return;
        }
        match event {
            // O pedido só vale durante o `RedrawRequested`.
            Event::Window(window::Event::RedrawRequested(_)) => {
                let bounds = layout.bounds();
                shell.request_input_method(&InputMethod::<&str>::Enabled {
                    cursor: Rectangle::new(bounds.position(), Size::new(1.0, 16.0)),
                    purpose: input_method::Purpose::Normal,
                    preedit: None,
                });
            }
            Event::InputMethod(input_method::Event::Commit(text)) if !text.is_empty() => {
                shell.publish((self.on_commit)(text.clone()));
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message, Theme, Renderer> From<ImeHost<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a + Clone,
    Theme: 'a,
    Renderer: 'a + renderer::Renderer,
{
    fn from(widget: ImeHost<'a, Message, Theme, Renderer>) -> Self {
        Element::new(widget)
    }
}
