//! Canvas de agentes. As coordenadas persistidas são as coordenadas da cena Flutter.

use iced::widget::canvas::{Action, Event};
use iced::widget::{button, canvas, column, container, row, text, text_input, Space};
use iced::{mouse, Alignment, Background, Border, Element, Fill, Point, Rectangle, Theme, Vector};

use crate::{labels, theme};

pub const NODE_WIDTH: f32 = 220.0;
pub const NODE_HEIGHT: f32 = 88.0;

// Flutter's MaterialIcons workspace_premium glyph is not in the embedded Symbols font.
const WORKSPACE_PREMIUM_ICON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><path transform="translate(0 512) scale(1 -1)" fill="#000" d="M207 220 256 257 305 220 287 281 336 320H275L256 380L237 320H176L225 281L207 220ZM427 299C427 393 350 469 256 469C162 469 85 393 85 299C85 255 102 216 128 186V21L256 64L384 21V186C410 216 427 255 427 299ZM256 427C327 427 384 369 384 299C384 228 327 171 256 171C185 171 128 228 128 299C128 369 185 427 256 427Z"/></svg>"##;

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub status: String,
    pub status_pulsing: bool,
    pub queued: usize,
    pub color: iced::Color,
    pub maestro: bool,
    pub harness_icon: Option<&'static [u8]>,
    pub harness_icon_monochrome: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Create,
    CreateAt(f32, f32),
    Move(String, f32, f32),
    Connect(String, String),
    Select(String),
    RemoveLink(String, String),
    Context(String, Point),
    RemoveLinkAt(String, String, Point),
    RemoveLinkConfirm(String, String),
    Focus(String),
    ToggleMaestro(String),
    CloseAgent(String),
    BeginRename(String),
    RenameInput(String),
    RenameCommit,
    DismissContext,
    ImportTeam,
    ExportTeam,
}

pub type Edge = (String, String, bool, usize, Option<String>);
#[derive(Debug, Clone)]
pub struct Pulse {
    pub from: String,
    pub to: String,
    pub progress: f32,
}

#[derive(Debug, Clone, Copy)]
enum Drag {
    Node(usize, Point, bool),
    Link(usize),
    Pan(Point),
}

#[derive(Debug)]
struct State {
    drag: Option<Drag>,
    scale: f32,
    offset: Vector,
    hovered: Option<(String, String, Point)>,
    link_cursor: Option<Point>,
    hovered_port: Option<Point>,
    hovered_maestro: Option<Point>,
    modifiers: iced::keyboard::Modifiers,
}

impl Default for State {
    fn default() -> Self {
        Self {
            drag: None,
            scale: 1.0,
            offset: Vector::ZERO,
            hovered: None,
            link_cursor: None,
            hovered_port: None,
            hovered_maestro: None,
            modifiers: iced::keyboard::Modifiers::NONE,
        }
    }
}

/// Cena do Flutter (4000 x 3000) e folga além das bordas, em px.
const SCENE_SIZE: (f32, f32) = (4000.0, 3000.0);
const PAN_MARGIN: f32 = 400.0;

/// Limita o deslocamento para a cena (com folga) nunca sair toda da vista.
fn clamp_offset(offset: Vector, viewport: iced::Size, scale: f32) -> Vector {
    let scale = scale.max(0.05);
    let axis = |value: f32, view: f32, scene: f32| {
        let min = view - scene * scale - PAN_MARGIN;
        let max = PAN_MARGIN;
        value.clamp(min.min(max), max)
    };
    Vector::new(
        axis(offset.x, viewport.width, SCENE_SIZE.0),
        axis(offset.y, viewport.height, SCENE_SIZE.1),
    )
}

pub struct ViewData {
    pub nodes: Vec<Node>,
    pub positions: Vec<(String, f32, f32)>,
    pub links: Vec<Edge>,
    pub pulses: Vec<Pulse>,
    pub context: Option<(String, Point)>,
    pub link_context: Option<(String, String, Point)>,
    pub rename: Option<(String, String)>,
    pub rename_error: bool,
}

pub fn view<'a>(data: ViewData) -> Element<'a, Message> {
    let ViewData {
        nodes,
        positions,
        links,
        pulses,
        context,
        link_context,
        rename,
        rename_error,
    } = data;
    if nodes.is_empty() {
        let content = column![
            text(labels::ICON_HUB_OUTLINED)
                .font(theme::FONT_ICON)
                .size(crate::tokens::TypeRole::Px36.size())
                .color(theme::palette().text4),
            Space::new().height(12),
            text(labels::AGENT_GRAPH_EMPTY_TITLE)
                .font(theme::font_body_semibold())
                .size(theme::SIZE_TITLE)
                .color(theme::palette().text),
            text(labels::AGENT_GRAPH_EMPTY_HINT)
                .font(theme::font_body())
                .size(theme::SIZE_BODY)
                .color(theme::palette().text3)
                .width(Fill)
                .center(),
            Space::new().height(16),
            create_button(),
        ]
        .width(Fill)
        .align_x(Alignment::Center);
        return container(
            container(content.width(360.0))
                .width(360.0)
                .center_x(Fill)
                .center_y(Fill),
        )
        .width(Fill)
        .height(Fill)
        .style(|_: &Theme| iced::widget::container::Style {
            background: Some(Background::Color(theme::palette().bg)),
            ..Default::default()
        })
        .into();
    }
    let surface = canvas(Program {
        nodes: nodes.clone(),
        positions,
        links,
        pulses,
    })
    .width(Fill)
    .height(Fill);
    let mut layers = iced::widget::stack![
        surface,
        container(create_button()).align_right(12).align_top(12)
    ];
    if let Some((id, at)) = context {
        let node = nodes.iter().find(|node| node.id == id);
        let maestro = node.is_some_and(|node| node.maestro);
        let close_label = if id.starts_with("ext:") {
            labels::AGENT_GRAPH_REMOVE_FROM_CANVAS
        } else {
            labels::AGENT_GRAPH_CLOSE_TAB
        };
        let actions = column![
            menu_action(
                labels::ICON_OPEN_IN_NEW,
                labels::AGENT_GRAPH_FOCUS,
                Message::Focus(id.clone()),
                false
            ),
            menu_action(
                labels::ICON_EDIT,
                labels::AGENT_GRAPH_RENAME,
                Message::BeginRename(id.clone()),
                false
            ),
            menu_action(
                labels::ICON_AUTO_AWESOME,
                if maestro {
                    labels::AGENT_GRAPH_REMOVE_MAESTRO
                } else {
                    labels::AGENT_GRAPH_MAKE_MAESTRO
                },
                Message::ToggleMaestro(id.clone()),
                false
            ),
            iced::widget::rule::horizontal(1),
            menu_action(
                labels::ICON_CLOSE,
                close_label,
                Message::CloseAgent(id),
                true
            ),
        ]
        .spacing(3);
        layers = layers.push(
            container(container(actions).padding(4).style(|_: &Theme| {
                iced::widget::container::Style {
                    background: Some(Background::Color(theme::palette().panel)),
                    border: Border {
                        color: theme::palette().border2,
                        width: 1.0,
                        radius: crate::tokens::Radius::Px5.px().into(),
                    },
                    ..Default::default()
                }
            }))
            .width(Fill)
            .height(Fill)
            .align_left(at.x.max(0.0))
            .align_top(at.y.max(0.0)),
        );
    }
    if let Some((_, name)) = rename {
        let name_error: Element<'_, Message> = if rename_error {
            text(labels::AGENT_GRAPH_NAME_TAKEN)
                .size(theme::SIZE_LABEL)
                .color(theme::palette().error)
                .into()
        } else {
            Space::new().height(0).into()
        };
        let form = column![
            text(labels::AGENT_GRAPH_RENAME_TITLE)
                .size(theme::SIZE_LABEL)
                .color(theme::palette().text),
            text_input(labels::AGENT_GRAPH_NAME_PLACEHOLDER, &name)
                .on_input(Message::RenameInput)
                .style(crate::panel_widgets::input_style),
            name_error,
            row![
                button(text(labels::DIALOG_CANCEL)).on_press(Message::DismissContext),
                button(text(labels::AGENT_GRAPH_RENAME)).on_press(Message::RenameCommit)
            ]
            .spacing(6)
        ]
        .spacing(6);
        layers = layers.push(
            container(form)
                .padding(10)
                .style(|_: &Theme| iced::widget::container::Style {
                    background: Some(Background::Color(theme::palette().panel)),
                    border: Border {
                        color: theme::palette().border,
                        width: 1.0,
                        radius: crate::tokens::Radius::Px5.px().into(),
                    },
                    ..Default::default()
                })
                .center_x(Fill)
                .center_y(Fill),
        );
    }
    if let Some((a, b, at)) = link_context {
        let menu = container(menu_action(
            labels::ICON_DELETE_OUTLINE,
            labels::AGENT_GRAPH_REMOVE_LINK,
            Message::RemoveLinkConfirm(a, b),
            true,
        ))
        .padding(4)
        .style(|_: &Theme| iced::widget::container::Style {
            background: Some(Background::Color(theme::palette().panel)),
            border: Border {
                color: theme::palette().border2,
                width: 1.0,
                radius: crate::tokens::Radius::Px5.px().into(),
            },
            ..Default::default()
        });
        layers = layers.push(
            container(menu)
                .width(Fill)
                .height(Fill)
                .align_left(at.x.max(0.0))
                .align_top(at.y.max(0.0)),
        );
    }
    layers.into()
}

fn menu_action<'a>(
    icon: &'static str,
    label: &'static str,
    message: Message,
    danger: bool,
) -> Element<'a, Message> {
    button(
        row![
            text(icon).font(theme::FONT_ICON).size(theme::SIZE_ICON),
            text(label).size(theme::SIZE_LABEL)
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(210)
    .on_press(message)
    .style(move |_: &Theme, status| button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then_some(Background::Color(theme::palette().panel3)),
        text_color: if danger {
            theme::palette().error
        } else {
            theme::palette().text
        },
        ..Default::default()
    })
    .into()
}

fn create_button<'a>() -> Element<'a, Message> {
    button(
        row![
            text(labels::ICON_PLUS).font(theme::FONT_ICON),
            text(labels::AGENT_GRAPH_NEW_AGENT)
        ]
        .spacing(8),
    )
    .padding([7, 12])
    .on_press(Message::Create)
    .style(|_: &Theme, status| button::Style {
        background: Some(Background::Color(
            if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                theme::palette().panel3
            } else {
                theme::palette().panel
            },
        )),
        text_color: theme::palette().text,
        border: Border {
            color: theme::palette().border,
            width: 1.0,
            radius: crate::tokens::Radius::Px5.px().into(),
        },
        ..Default::default()
    })
    .into()
}

struct Program {
    nodes: Vec<Node>,
    positions: Vec<(String, f32, f32)>,
    links: Vec<Edge>,
    pulses: Vec<Pulse>,
}

impl Program {
    fn at(&self, id: &str) -> Point {
        self.positions
            .iter()
            .find(|(key, _, _)| key == id)
            .map_or(Point::new(80.0, 80.0), |(_, x, y)| Point::new(*x, *y))
    }
    fn node_at(&self, point: Point, offset: Vector, scale: f32) -> Option<(usize, bool)> {
        self.nodes.iter().enumerate().find_map(|(index, node)| {
            let at = self.at(&node.id);
            let x = at.x * scale + offset.x;
            let y = at.y * scale + offset.y;
            let port = point.x >= x + NODE_WIDTH * scale - crate::tokens::Radius::Px7.px() * scale
                && point.x <= x + (NODE_WIDTH + crate::tokens::Radius::Px7.px()) * scale
                && point.y >= y + (NODE_HEIGHT / 2.0 - crate::tokens::Radius::Px7.px()) * scale
                && point.y <= y + (NODE_HEIGHT / 2.0 + crate::tokens::Radius::Px7.px()) * scale;
            let card = point.x >= x
                && point.x <= x + NODE_WIDTH * scale
                && point.y >= y
                && point.y <= y + NODE_HEIGHT * scale;
            (port || card).then_some((index, port))
        })
    }

    fn maestro_at(&self, point: Point, offset: Vector, scale: f32) -> bool {
        self.nodes.iter().any(|node| {
            if !node.maestro {
                return false;
            }
            let at = self.at(&node.id);
            let left = at.x * scale + offset.x + NODE_WIDTH - 28.0 * scale;
            let top = at.y * scale + offset.y + 14.0 * scale;
            point.x >= left
                && point.x <= left + 16.0 * scale
                && point.y >= top
                && point.y <= top + 16.0 * scale
        })
    }
}

fn link_at(
    program: &Program,
    point: Point,
    offset: Vector,
    scale: f32,
) -> Option<(String, String)> {
    program.links.iter().find_map(|(a, b, _, _, _)| {
        let (start, c1, c2, end) = cable_curve(program.at(a), program.at(b));
        let near = (0..=32).any(|step| {
            let scene = cubic(start, c1, c2, end, step as f32 / 32.0);
            let screen = Point::new(scene.x * scale + offset.x, scene.y * scale + offset.y);
            let distance = point - screen;
            (distance.x * distance.x + distance.y * distance.y).sqrt() < 8.0
        });
        near.then(|| (a.clone(), b.clone()))
    })
}

fn cable_curve(a: Point, b: Point) -> (Point, Point, Point, Point) {
    let forward = b.x >= a.x;
    let start = a + Vector::new(if forward { NODE_WIDTH } else { 0.0 }, NODE_HEIGHT / 2.0);
    let end = b + Vector::new(if forward { 0.0 } else { NODE_WIDTH }, NODE_HEIGHT / 2.0);
    let dx = ((end.x - start.x).abs() / 2.0).max(48.0) * if forward { 1.0 } else { -1.0 };
    (
        start,
        start + Vector::new(dx, 0.0),
        end - Vector::new(dx, 0.0),
        end,
    )
}

pub fn name_is_available(name: &str, taken: &[String]) -> bool {
    let candidate = name.trim();
    !candidate.is_empty()
        && !taken
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(candidate))
}

impl canvas::Program<Message> for Program {
    type State = State;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                let point = cursor.position_in(bounds)?;
                if let Some((index, _)) = self.node_at(point, state.offset, state.scale.max(0.05)) {
                    let node = self.nodes.get(index)?;
                    return Some(
                        Action::publish(Message::Context(node.id.clone(), point)).and_capture(),
                    );
                }
                if let Some((a, b)) = link_at(self, point, state.offset, state.scale.max(0.05)) {
                    if self.links.iter().any(|(left, right, defined, _, _)| {
                        *defined && ((left == &a && right == &b) || (left == &b && right == &a))
                    }) {
                        return Some(
                            Action::publish(Message::RemoveLinkAt(a, b, point)).and_capture(),
                        );
                    }
                }
                let scale = state.scale.max(0.05);
                Some(
                    Action::publish(Message::CreateAt(
                        (point.x - state.offset.x) / scale,
                        (point.y - state.offset.y) / scale,
                    ))
                    .and_capture(),
                )
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let point = cursor.position_in(bounds)?;
                if let Some((index, port)) =
                    self.node_at(point, state.offset, state.scale.max(0.05))
                {
                    state.drag = Some(if port {
                        Drag::Link(index)
                    } else {
                        Drag::Node(index, point, false)
                    });
                    return Some(Action::publish(Message::DismissContext).and_capture());
                } else {
                    state.drag = Some(Drag::Pan(point));
                }
                Some(Action::publish(Message::DismissContext).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let point = Point::new(position.x - bounds.x, position.y - bounds.y);
                match state.drag {
                    Some(Drag::Node(index, previous, moved)) => {
                        let node = self.nodes.get(index)?;
                        let moved = moved || point != previous;
                        if !moved {
                            return Some(Action::request_redraw().and_capture());
                        }
                        let at = self.at(&node.id);
                        let next = Point::new(
                            (at.x + (point.x - previous.x) / state.scale.max(0.05))
                                .clamp(0.0, 3780.0),
                            (at.y + (point.y - previous.y) / state.scale.max(0.05))
                                .clamp(0.0, 2912.0),
                        );
                        state.drag = Some(Drag::Node(index, point, true));
                        Some(
                            Action::publish(Message::Move(node.id.clone(), next.x, next.y))
                                .and_capture(),
                        )
                    }
                    Some(Drag::Pan(previous)) => {
                        state.offset = clamp_offset(
                            state.offset + (point - previous),
                            bounds.size(),
                            state.scale,
                        );
                        state.drag = Some(Drag::Pan(point));
                        Some(Action::request_redraw().and_capture())
                    }
                    Some(Drag::Link(_)) => {
                        state.link_cursor = Some(point);
                        Some(Action::request_redraw().and_capture())
                    }
                    None => {
                        state.hovered = link_at(self, point, state.offset, state.scale)
                            .map(|(a, b)| (a, b, point));
                        state.hovered_port = self
                            .node_at(point, state.offset, state.scale)
                            .filter(|(_, port)| *port)
                            .map(|_| point);
                        state.hovered_maestro = self
                            .maestro_at(point, state.offset, state.scale)
                            .then_some(point);
                        Some(Action::request_redraw())
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let drag = state.drag.take();
                state.link_cursor = None;
                if let Some(Drag::Node(index, _, false)) = drag {
                    return self
                        .nodes
                        .get(index)
                        .map(|node| Action::publish(Message::Select(node.id.clone())));
                }
                let Some(Drag::Link(from)) = drag else {
                    return None;
                };
                let point = cursor.position_in(bounds)?;
                let target = self
                    .node_at(point, state.offset, state.scale.max(0.05))
                    .map(|(to, _)| to)?;
                if from == target {
                    return None;
                }
                let from = self.nodes.get(from)?;
                let target = self.nodes.get(target)?;
                Some(
                    Action::publish(Message::Connect(from.id.clone(), target.id.clone()))
                        .and_capture(),
                )
            }
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
                None
            }
            // Trackpad (deltas em pixels, com inércia): rolar o canvas move a vista;
            // só Cmd/Ctrl + rolagem dá zoom. A roda do mouse (linhas) dá zoom direto.
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x, y },
            }) if !state.modifiers.command() && !state.modifiers.control() => {
                cursor.position_in(bounds)?;
                state.offset = clamp_offset(
                    state.offset + Vector::new(*x, *y),
                    bounds.size(),
                    state.scale,
                );
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let point = cursor.position_in(bounds)?;
                let amount = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y * 0.08,
                    mouse::ScrollDelta::Pixels { y, .. } => *y * 0.001,
                };
                let previous = state.scale.max(0.05);
                let next = (previous * (1.0 + amount).clamp(0.5, 1.5)).clamp(0.3, 2.0);
                let relative = point - state.offset;
                let scene = Point::new(relative.x / previous, relative.y / previous);
                state.offset = Vector::new(point.x - scene.x * next, point.y - scene.y * next);
                state.scale = next;
                Some(Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                state.hovered = None;
                state.hovered_port = None;
                state.hovered_maestro = None;
                Some(Action::request_redraw())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &iced::Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let geometry = canvas::Cache::new().draw(renderer, bounds.size(), |frame| {
            frame.with_save(|frame| {
                frame.translate(state.offset);
                frame.scale(state.scale.max(0.05));
                for (a, b, defined, count, _) in &self.links {
                    if !self.nodes.iter().any(|node| node.id == *a)
                        || !self.nodes.iter().any(|node| node.id == *b)
                    {
                        continue;
                    }
                    let (start, c1, c2, end) = cable_curve(self.at(a), self.at(b));
                    let path = canvas::Path::new(|builder| {
                        builder.move_to(start);
                        builder.bezier_curve_to(c1, c2, end);
                    });
                    let hovered = state
                        .hovered
                        .as_ref()
                        .is_some_and(|(ha, hb, _)| (ha == a && hb == b) || (ha == b && hb == a));
                    let color = if hovered {
                        theme::palette().accent
                    } else if *defined {
                        theme::palette().text2
                    } else {
                        theme::palette().text3
                    };
                    if *defined {
                        frame.stroke(
                            &path,
                            canvas::Stroke::default()
                                .with_color(color)
                                .with_width(2.0 + (*count).min(10) as f32 * 0.35)
                                .with_line_cap(canvas::LineCap::Round),
                        );
                    } else {
                        for segment in 0..32 {
                            if segment % 2 == 1 {
                                continue;
                            }
                            let from = cubic(start, c1, c2, end, segment as f32 / 32.0);
                            let to = cubic(start, c1, c2, end, (segment + 1) as f32 / 32.0);
                            let dash = canvas::Path::line(from, to);
                            frame.stroke(
                                &dash,
                                canvas::Stroke::default()
                                    .with_color(color)
                                    .with_width(1.5 + (*count).min(10) as f32 * 0.35)
                                    .with_line_cap(canvas::LineCap::Round),
                            );
                        }
                    }
                }
                for pulse in &self.pulses {
                    if pulse.from == pulse.to
                        || !self.links.iter().any(|(a, b, _, _, _)| {
                            (a == &pulse.from && b == &pulse.to)
                                || (a == &pulse.to && b == &pulse.from)
                        })
                    {
                        continue;
                    }
                    let Some(from) = self
                        .positions
                        .iter()
                        .find(|(id, _, _)| id == &pulse.from)
                        .map(|(_, x, y)| Point::new(*x, *y))
                    else {
                        continue;
                    };
                    let Some(to) = self
                        .positions
                        .iter()
                        .find(|(id, _, _)| id == &pulse.to)
                        .map(|(_, x, y)| Point::new(*x, *y))
                    else {
                        continue;
                    };
                    if !self.nodes.iter().any(|node| node.id == pulse.from)
                        || !self.nodes.iter().any(|node| node.id == pulse.to)
                    {
                        continue;
                    }
                    let (start, c1, c2, end) = cable_curve(from, to);
                    let at = cubic(start, c1, c2, end, pulse.progress);
                    let color = self
                        .nodes
                        .iter()
                        .find(|node| node.id == pulse.from)
                        .map_or(theme::palette().accent, |node| node.color);
                    frame.fill(
                        &canvas::Path::circle(at, 8.0),
                        color.scale_alpha(crate::tokens::Alpha::P25.value()),
                    );
                    frame.fill(&canvas::Path::circle(at, 4.0), color);
                }
                if let (Some(Drag::Link(index)), Some(cursor)) = (state.drag, state.link_cursor) {
                    if let Some(node) = self.nodes.get(index) {
                        let from = self.at(&node.id) + Vector::new(NODE_WIDTH, NODE_HEIGHT / 2.0);
                        let cursor = Point::new(
                            (cursor.x - state.offset.x) / state.scale.max(0.05),
                            (cursor.y - state.offset.y) / state.scale.max(0.05),
                        );
                        let delta = cursor - from;
                        for segment in 0..32 {
                            if segment % 2 == 1 {
                                continue;
                            }
                            let a = from + delta * (segment as f32 / 32.0);
                            let b = from + delta * ((segment + 1) as f32 / 32.0);
                            frame.stroke(
                                &canvas::Path::line(a, b),
                                canvas::Stroke::default()
                                    .with_color(theme::palette().accent)
                                    .with_width(2.0),
                            );
                        }
                    }
                }
                for node in &self.nodes {
                    let at = self.at(&node.id);
                    let card = canvas::Path::rounded_rectangle(
                        at,
                        iced::Size::new(NODE_WIDTH, NODE_HEIGHT),
                        8.0.into(),
                    );
                    let shadow = canvas::Path::rounded_rectangle(
                        at + Vector::new(0.0, 2.0),
                        iced::Size::new(NODE_WIDTH, NODE_HEIGHT),
                        8.0.into(),
                    );
                    frame.fill(&shadow, theme::palette().shadow);
                    frame.fill(&card, theme::palette().panel2);
                    frame.stroke(
                        &card,
                        canvas::Stroke::default()
                            .with_color(node.color.scale_alpha(crate::tokens::Alpha::P70.value()))
                            .with_width(1.0),
                    );
                    if let Some(bytes) = node.harness_icon {
                        let icon = iced::advanced::graphics::geometry::Svg::new(
                            crate::file_icons::embedded_svg(bytes),
                        );
                        let icon = if node.harness_icon_monochrome {
                            icon.color(theme::palette().text)
                        } else {
                            icon
                        };
                        frame.draw_svg(
                            Rectangle::new(
                                Point::new(at.x + 14.0, at.y + 10.0),
                                iced::Size::new(16.0, 16.0),
                            ),
                            icon,
                        );
                    }
                    frame.fill_text(canvas::Text {
                        content: node.label.clone(),
                        position: Point::new(
                            at.x + if node.harness_icon.is_some() {
                                38.0
                            } else {
                                14.0
                            },
                            at.y + 22.0,
                        ),
                        max_width: if node.harness_icon.is_some() {
                            if node.maestro {
                                154.0
                            } else {
                                170.0
                            }
                        } else if node.maestro {
                            162.0
                        } else {
                            190.0
                        },
                        color: theme::palette().text,
                        size: 13.0.into(),
                        font: theme::font_body_semibold(),
                        ..Default::default()
                    });
                    frame.fill_text(canvas::Text {
                        content: node.detail.clone(),
                        position: Point::new(
                            at.x + if node.id.starts_with("ext:") {
                                66.0
                            } else {
                                14.0
                            },
                            at.y + 48.0,
                        ),
                        max_width: if node.id.starts_with("ext:") {
                            142.0
                        } else {
                            190.0
                        },
                        color: theme::palette().text3,
                        size: 11.0.into(),
                        font: if node.id.starts_with("ext:") {
                            theme::font_body()
                        } else {
                            theme::FONT_MONO
                        },
                        ..Default::default()
                    });
                    if node.id.starts_with("ext:") {
                        let badge = canvas::Path::rounded_rectangle(
                            Point::new(at.x + 14.0, at.y + 38.0),
                            iced::Size::new(46.0, 14.0),
                            4.0.into(),
                        );
                        frame.fill(&badge, theme::palette().panel3);
                        frame.stroke(
                            &badge,
                            canvas::Stroke::default()
                                .with_color(theme::palette().border2)
                                .with_width(1.0),
                        );
                        frame.fill_text(canvas::Text {
                            content: labels::AGENT_GRAPH_DESKTOP_BADGE.to_owned(),
                            position: Point::new(at.x + 19.0, at.y + 48.0),
                            max_width: 36.0,
                            color: theme::palette().text2,
                            size: 10.0.into(),
                            font: theme::font_body(),
                            ..Default::default()
                        });
                    }
                    if node.maestro {
                        frame.draw_svg(
                            Rectangle::new(
                                Point::new(at.x + NODE_WIDTH - 28.0, at.y + 14.0),
                                iced::Size::new(16.0, 16.0),
                            ),
                            iced::advanced::graphics::geometry::Svg::new(
                                crate::file_icons::embedded_svg(WORKSPACE_PREMIUM_ICON),
                            )
                            .color(node.color),
                        );
                    }
                    let status_color = match node.status.as_str() {
                        labels::AGENT_GRAPH_STATUS_WORKING => theme::palette().accent,
                        labels::AGENT_GRAPH_STATUS_WAITING => theme::palette().warn,
                        labels::AGENT_GRAPH_STATUS_IDLE => theme::palette().text3,
                        labels::AGENT_GRAPH_STATUS_ONLINE => theme::palette().online,
                        labels::AGENT_GRAPH_STATUS_OFFLINE => theme::palette().text4,
                        _ => node.color,
                    };
                    let dot = canvas::Path::circle(Point::new(at.x + 17.5, at.y + 69.5), 3.5);
                    frame.fill(
                        &dot,
                        status_color.scale_alpha(if node.status_pulsing { 0.35 } else { 1.0 }),
                    );
                    let queued = if node.queued > 0 {
                        format!(" · {}", labels::agent_graph_queued(node.queued))
                    } else {
                        String::new()
                    };
                    frame.fill_text(canvas::Text {
                        content: format!("{}{queued}", node.status),
                        position: Point::new(at.x + 27.0, at.y + 74.0),
                        max_width: 177.0,
                        color: status_color,
                        size: 11.0.into(),
                        font: theme::font_body(),
                        ..Default::default()
                    });
                    let port = canvas::Path::circle(
                        Point::new(at.x + NODE_WIDTH, at.y + NODE_HEIGHT / 2.0),
                        crate::tokens::Radius::Px7.px(),
                    );
                    frame.fill(&port, theme::palette().panel);
                    frame.stroke(
                        &port,
                        canvas::Stroke::default()
                            .with_color(node.color)
                            .with_width(2.0),
                    );
                }
                if let Some(cursor) = state.hovered_port {
                    let scale = state.scale.max(0.05);
                    let origin = Point::new(
                        (cursor.x - state.offset.x) / scale + 10.0,
                        (cursor.y - state.offset.y) / scale + 10.0,
                    );
                    let width = 220.0;
                    let tip = canvas::Path::rounded_rectangle(
                        origin,
                        iced::Size::new(width, 26.0),
                        5.0.into(),
                    );
                    frame.fill(&tip, theme::palette().panel);
                    frame.stroke(
                        &tip,
                        canvas::Stroke::default()
                            .with_color(theme::palette().border2)
                            .with_width(1.0 / scale),
                    );
                    frame.fill_text(canvas::Text {
                        content: labels::AGENT_GRAPH_CONNECT_HINT.to_owned(),
                        position: origin + Vector::new(8.0 / scale, 17.0 / scale),
                        max_width: width - 16.0 / scale,
                        color: theme::palette().text2,
                        size: (theme::SIZE_LABEL / scale).into(),
                        font: theme::font_body(),
                        ..Default::default()
                    });
                }
                if let Some((a, b, cursor)) = &state.hovered {
                    if let Some((_, _, defined, count, preview)) = self.links.iter().find(|edge| {
                        (&edge.0 == a && &edge.1 == b) || (&edge.0 == b && &edge.1 == a)
                    }) {
                        let scale = state.scale.max(0.05);
                        let origin = Point::new(
                            (cursor.x - state.offset.x) / scale + 12.0,
                            (cursor.y - state.offset.y) / scale + 12.0,
                        );
                        let mut rows: Vec<(String, iced::Color, usize)> = Vec::new();
                        if *defined {
                            rows.push((
                                labels::AGENT_GRAPH_LINKED.to_owned(),
                                theme::palette().text,
                                1,
                            ));
                        }
                        if *count > 0 {
                            rows.push((
                                labels::agent_graph_message_count(*count),
                                theme::palette().text2,
                                1,
                            ));
                        }
                        if let Some(preview) = preview {
                            rows.push((
                                wrap_tooltip_text(&labels::agent_graph_last_message(preview), 40),
                                theme::palette().text3,
                                3,
                            ));
                        }
                        if *defined {
                            rows.push((
                                labels::AGENT_GRAPH_REMOVE_LINK_HINT.to_owned(),
                                theme::palette().text4,
                                1,
                            ));
                        }
                        if !rows.is_empty() {
                            let width = 280.0 / scale;
                            let height = (16.0
                                + rows.iter().map(|row| row.2).sum::<usize>() as f32 * 14.0)
                                / scale;
                            let shadow = canvas::Path::rounded_rectangle(
                                origin + Vector::new(0.0, 2.0),
                                iced::Size::new(width, height),
                                6.0.into(),
                            );
                            frame.fill(&shadow, theme::palette().shadow);
                            let tooltip = canvas::Path::rounded_rectangle(
                                origin,
                                iced::Size::new(width, height),
                                6.0.into(),
                            );
                            frame.fill(&tooltip, theme::palette().panel3);
                            frame.stroke(
                                &tooltip,
                                canvas::Stroke::default()
                                    .with_color(theme::palette().border)
                                    .with_width(1.0 / scale),
                            );
                            let mut line = 0;
                            for (content, color, lines) in rows {
                                frame.fill_text(canvas::Text {
                                    content,
                                    position: Point::new(
                                        origin.x + 10.0 / scale,
                                        origin.y + (16.0 + line as f32 * 14.0) / scale,
                                    ),
                                    max_width: width - 20.0 / scale,
                                    color,
                                    size: (11.0 / scale).into(),
                                    font: theme::font_body(),
                                    ..Default::default()
                                });
                                line += lines;
                            }
                        }
                    }
                }
                if let Some(cursor) = state.hovered_maestro {
                    let origin = Point::new(
                        (cursor.x - state.offset.x) / state.scale.max(0.05) + 10.0,
                        (cursor.y - state.offset.y) / state.scale.max(0.05) + 10.0,
                    );
                    let tip = canvas::Path::rounded_rectangle(
                        origin,
                        iced::Size::new(88.0, 26.0),
                        5.0.into(),
                    );
                    frame.fill(&tip, theme::palette().panel);
                    frame.stroke(
                        &tip,
                        canvas::Stroke::default()
                            .with_color(theme::palette().border2)
                            .with_width(1.0),
                    );
                    frame.fill_text(canvas::Text {
                        content: labels::AGENT_GRAPH_MAESTRO.to_owned(),
                        position: origin + Vector::new(8.0, 17.0),
                        max_width: 72.0,
                        color: theme::palette().text2,
                        size: theme::SIZE_LABEL.into(),
                        font: theme::font_body(),
                        ..Default::default()
                    });
                }
            });
        });
        vec![geometry]
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        cursor
            .position_in(bounds)
            .and_then(|point| self.node_at(point, state.offset, state.scale.max(0.05)))
            .map_or(mouse::Interaction::default(), |(_, port)| {
                if port {
                    mouse::Interaction::Crosshair
                } else {
                    mouse::Interaction::Pointer
                }
            })
    }
}

fn wrap_tooltip_text(text: &str, width: usize) -> String {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let needed =
            current.chars().count() + usize::from(!current.is_empty()) + word.chars().count();
        if needed > width && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.len() > 3 {
        lines.truncate(3);
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines.join("\n")
}

fn cubic(p0: Point, p1: Point, p2: Point, p3: Point, t: f32) -> Point {
    let u = 1.0 - t;
    Point::new(
        p0.x * u.powi(3)
            + 3.0 * p1.x * u.powi(2) * t
            + 3.0 * p2.x * u * t.powi(2)
            + p3.x * t.powi(3),
        p0.y * u.powi(3)
            + 3.0 * p1.y * u.powi(2) * t
            + 3.0 * p2.y * u * t.powi(2)
            + p3.y * t.powi(3),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, x: f32, y: f32) -> Program {
        Program {
            nodes: vec![Node {
                id: id.to_owned(),
                label: String::new(),
                detail: String::new(),
                status: String::new(),
                status_pulsing: false,
                queued: 0,
                color: iced::Color::BLACK,
                maestro: false,
                harness_icon: None,
                harness_icon_monochrome: false,
            }],
            positions: vec![(id.to_owned(), x, y)],
            links: Vec::new(),
            pulses: Vec::new(),
        }
    }

    #[test]
    fn rename_name_validation_is_trimmed_case_insensitive_and_excludes_current() {
        assert!(name_is_available(" Alice ", &[]));
        assert!(!name_is_available("ALICE", &["Alice".into()]));
        assert!(!name_is_available("  ", &[]));
    }

    #[test]
    fn node_and_port_hit_testing_matches_canvas_geometry() {
        let program = node("a", 80.0, 80.0);
        assert_eq!(
            program.node_at(Point::new(90.0, 90.0), Vector::ZERO, 1.0),
            Some((0, false))
        );
        assert_eq!(
            program.node_at(Point::new(300.0, 124.0), Vector::ZERO, 1.0),
            Some((0, true))
        );
        assert_eq!(
            program.node_at(Point::new(320.0, 124.0), Vector::ZERO, 1.0),
            None
        );
    }

    #[test]
    fn cable_hit_testing_tracks_the_bezier_in_screen_coordinates() {
        let mut program = node("a", 80.0, 80.0);
        program.nodes.push(Node {
            id: "b".into(),
            label: String::new(),
            detail: String::new(),
            status: String::new(),
            status_pulsing: false,
            queued: 0,
            color: iced::Color::BLACK,
            maestro: false,
            harness_icon: None,
            harness_icon_monochrome: false,
        });
        program.positions.push(("b".into(), 400.0, 80.0));
        program.links.push(("a".into(), "b".into(), true, 0, None));
        assert_eq!(
            link_at(&program, Point::new(350.0, 124.0), Vector::ZERO, 1.0),
            Some(("a".into(), "b".into()))
        );
        assert_eq!(
            link_at(&program, Point::new(350.0, 145.0), Vector::ZERO, 1.0),
            None
        );
    }

    #[test]
    fn cable_curve_geometry_has_expected_endpoints_in_both_directions() {
        let (forward_start, _, _, forward_end) =
            cable_curve(Point::new(80.0, 80.0), Point::new(400.0, 80.0));
        let (reverse_start, _, _, reverse_end) =
            cable_curve(Point::new(400.0, 80.0), Point::new(80.0, 80.0));
        assert_eq!(forward_start, Point::new(300.0, 124.0));
        assert_eq!(forward_end, Point::new(400.0, 124.0));
        assert_eq!(reverse_start, Point::new(400.0, 124.0));
        assert_eq!(reverse_end, Point::new(300.0, 124.0));
    }
}

#[cfg(test)]
mod pan_clamp_tests {
    use super::*;

    #[test]
    fn clicar_no_fundo_nao_empurra_a_cena_para_fora() {
        let viewport = iced::Size::new(1000.0, 700.0);
        // Sem arrastar (delta zero), o deslocamento não pode ser alterado.
        assert_eq!(
            clamp_offset(Vector::new(0.0, 0.0), viewport, 1.0),
            Vector::new(0.0, 0.0)
        );
        assert_eq!(
            clamp_offset(Vector::new(120.0, -80.0), viewport, 1.0),
            Vector::new(120.0, -80.0)
        );
    }

    #[test]
    fn deslocamento_fica_dentro_dos_limites_da_cena() {
        let viewport = iced::Size::new(1000.0, 700.0);
        let far = clamp_offset(Vector::new(9999.0, -9999.0), viewport, 1.0);
        assert_eq!(far.x, 400.0);
        assert_eq!(far.y, 700.0 - 3000.0 - 400.0);
    }
}
