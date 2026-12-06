//! Componentes T1 da POC. A seleção de material fica concentrada aqui.

use iced::gradient::Linear;
use iced::widget::{button, canvas, column, container, row, stack, Space};
use iced::{
    Background, Border, Color, Element, Length, Point, Rectangle, Shadow, Size, Theme, Vector,
};

use crate::material::{self, Material};
use crate::tokens::Radius;

pub use crate::material::GlassLevel;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassButton {
    Plain,
    Selected,
    Prominent,
    Danger,
}

fn shadow(level: GlassLevel) -> Shadow {
    let metrics = material::tokens().shadow(level);
    Shadow {
        color: Color {
            a: metrics.alpha,
            ..Color::BLACK
        },
        offset: Vector::new(0.0, metrics.offset_y),
        blur_radius: metrics.blur,
    }
}

fn panel_style(level: GlassLevel, radius: f32, alpha: f32) -> container::Style {
    let tokens = material::tokens();
    container::Style {
        background: Some(Background::Color(Color {
            a: alpha,
            ..tokens.tint
        })),
        border: Border {
            radius: radius.into(),
            ..Default::default()
        },
        shadow: shadow(level),
        ..Default::default()
    }
}

struct Rim {
    radius: f32,
}

struct ShellCornerMask {
    radius: f32,
    origin: Point,
}

impl<Message> canvas::Program<Message> for ShellCornerMask {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let radius = self.radius.ceil() as i32;
        let window_width = bounds.width + self.origin.x + crate::tokens::Space::S2.px();
        let window_height = bounds.height + self.origin.y + crate::tokens::Space::S2.px();
        for y in 0..radius {
            for x in 0..radius {
                for (right, bottom) in [(false, false), (true, false), (false, true), (true, true)]
                {
                    let far_x = self.radius - x as f32;
                    let far_y = self.radius - y as f32;
                    if far_x.powi(2) + far_y.powi(2) <= self.radius.powi(2) {
                        continue;
                    }
                    let local_x = if right {
                        bounds.width - x as f32 - 1.0
                    } else {
                        x as f32
                    };
                    let local_y = if bottom {
                        bounds.height - y as f32 - 1.0
                    } else {
                        y as f32
                    };
                    let global_x = self.origin.x + local_x;
                    let global_y = self.origin.y + local_y;
                    let color =
                        shell_backdrop_color(global_x, global_y, window_width, window_height);
                    frame.fill_rectangle(
                        Point::new(local_x, local_y),
                        Size::new(1.02, 1.02),
                        color,
                    );
                }
            }
        }
        vec![frame.into_geometry()]
    }
}

fn shell_backdrop_color(x: f32, y: f32, width: f32, height: f32) -> Color {
    let ambient = crate::ambient::sample(x, y, Size::new(width, height));
    let tokens = material::tokens();
    over(
        ambient,
        Color {
            a: 0.72,
            ..tokens.tint
        },
    )
}

impl<Message> canvas::Program<Message> for Rim {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let rect = Rectangle {
            x: 0.5,
            y: 0.5,
            width: (bounds.width - 1.0).max(0.0),
            height: (bounds.height - 1.0).max(0.0),
        };
        let path = canvas::Path::rounded_rectangle(
            Point::new(rect.x, rect.y),
            Size::new(rect.width, rect.height),
            (self.radius - 0.5).max(0.0).into(),
        );
        let tokens = material::tokens();
        let mut gradient = canvas::gradient::Linear::new(
            Point::new(0.0, 0.0),
            Point::new(rect.width, rect.height),
        );
        for stop in tokens.rim_gradient {
            let color = if tokens.light_variant {
                Color::BLACK
            } else {
                Color::WHITE
            };
            gradient = gradient.add_stop(
                stop.position,
                Color {
                    a: stop.alpha,
                    ..color
                },
            );
        }
        frame.stroke(
            &path,
            canvas::Stroke {
                style: canvas::Style::Gradient(gradient.into()),
                width: tokens.rim_width,
                line_join: canvas::LineJoin::Round,
                ..Default::default()
            },
        );
        if tokens.light_variant {
            let highlight = canvas::Path::line(
                Point::new(self.radius, 1.5),
                Point::new((rect.width - self.radius).max(self.radius), 1.5),
            );
            frame.stroke(
                &highlight,
                canvas::Stroke::default()
                    .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.55))
                    .with_width(1.0)
                    .with_line_cap(canvas::LineCap::Round),
            );
        }
        vec![frame.into_geometry()]
    }
}

fn hairline_gradient() -> Linear {
    let (color, alpha) = if material::tokens().light_variant {
        (Color::BLACK, 0.10)
    } else {
        (Color::WHITE, 0.12)
    };
    Linear::new(iced::Radians::from(std::f32::consts::FRAC_PI_2))
        .add_stop(0.0, Color::TRANSPARENT)
        .add_stop(0.18, Color { a: alpha, ..color })
        .add_stop(0.82, Color { a: alpha, ..color })
        .add_stop(1.0, Color::TRANSPARENT)
}

pub fn glass_hairline_h<'a, M: 'a>() -> Element<'a, M> {
    container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(|_: &Theme| {
            let line = hairline_gradient();
            container::Style {
                background: Some(Background::Gradient(line.into())),
                ..Default::default()
            }
        })
        .into()
}

fn sheen_style(radius: f32) -> container::Style {
    let tokens = material::tokens();
    let clear = Color {
        a: 0.0,
        ..tokens.sheen
    };
    let gradient = Linear::new(iced::Radians::from(0.0))
        .add_stop(0.0, tokens.sheen)
        .add_stop(tokens.sheen_stop, clear)
        .add_stop(1.0, Color::TRANSPARENT);
    container::Style {
        background: Some(Background::Gradient(gradient.into())),
        border: Border {
            radius: radius.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn glass_panel<'a, M: 'a>(
    content: Element<'a, M>,
    level: GlassLevel,
    radius: Radius,
) -> Element<'a, M> {
    glass_panel_inner(content, level, radius, None)
}

fn glass_panel_inner<'a, M: 'a>(
    content: Element<'a, M>,
    level: GlassLevel,
    radius: Radius,
    shell_mask: Option<(f32, f32)>,
) -> Element<'a, M> {
    if material::active() == Material::Solid {
        return content;
    }
    let radius = radius.px();
    let base = container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_: &Theme| panel_style(level, radius, material::tokens().tint_alpha));
    let sheen = container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_: &Theme| sheen_style(radius));
    let rim = canvas(Rim { radius })
        .width(Length::Fill)
        .height(Length::Fill);
    let layers = match shell_mask {
        Some((origin_x, origin_y)) => stack![
            base,
            sheen,
            content,
            canvas(ShellCornerMask {
                radius,
                origin: Point::new(origin_x, origin_y),
            })
            .width(Length::Fill)
            .height(Length::Fill),
            rim
        ],
        None => stack![base, sheen, content, rim],
    };
    container(layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true)
        .style(move |_: &Theme| container::Style {
            border: Border {
                radius: radius.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

pub fn toolbar<'a, M: 'a>(content: Element<'a, M>) -> Element<'a, M> {
    if material::active() == Material::Solid {
        return content;
    }
    let panel = container(stack![
        container(Space::new().width(Length::Fill).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_: &Theme| panel_style(GlassLevel::E2, 0.0, material::tokens().tint_alpha)),
        container(Space::new().width(Length::Fill).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_: &Theme| sheen_style(0.0)),
        content,
        container(glass_hairline_h::<M>())
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(iced::alignment::Vertical::Bottom),
    ])
    .width(Length::Fill)
    .height(Length::Fixed(crate::theme::TOPBAR_HEIGHT))
    .into();
    panel
}

/// Combina a barra superior e o rail numa única camada de vidro, com o conteúdo
/// de trabalho flutuando sobre ela como um cartão.
pub fn glass_shell<'a, M: 'a>(
    header: Element<'a, M>,
    rail: Option<Element<'a, M>>,
    content: Element<'a, M>,
) -> Element<'a, M> {
    let has_rail = rail.is_some();
    let content_card = glass_panel_inner(
        content,
        GlassLevel::E2,
        Radius::Px16,
        Some((
            if has_rail {
                crate::theme::RAIL_WIDTH + crate::tokens::Space::S2.px()
            } else {
                crate::tokens::Space::S2.px()
            },
            crate::theme::TOPBAR_HEIGHT + crate::tokens::Space::S2.px(),
        )),
    );
    let work_area = container(content_card)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(crate::tokens::Space::S2.px());
    let body = match rail {
        Some(rail) => row![rail, work_area]
            .width(Length::Fill)
            .height(Length::Fill),
        None => row![work_area].width(Length::Fill).height(Length::Fill),
    };
    let chrome = container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_: &Theme| panel_style(GlassLevel::E2, 0.0, 0.72));
    let sheen = container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_: &Theme| sheen_style(0.0));
    let layout = column![header, body]
        .width(Length::Fill)
        .height(Length::Fill);
    container(stack![chrome, sheen, layout])
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

pub fn button_style(
    kind: GlassButton,
    status: button::Status,
    solid: button::Style,
) -> button::Style {
    if material::active() == Material::Solid {
        return solid;
    }
    let tokens = material::tokens();
    let mut style = match kind {
        GlassButton::Plain => button::Style {
            background: None,
            text_color: crate::theme::palette().text3,
            border: Border {
                radius: Radius::Full.px().into(),
                ..Default::default()
            },
            ..Default::default()
        },
        GlassButton::Selected => button::Style {
            background: Some(Background::Gradient(
                Linear::new(iced::Radians::from(0.0))
                    .add_stop(
                        0.0,
                        over(
                            crate::theme::palette().accent_soft,
                            Color::from_rgba(1.0, 1.0, 1.0, 0.06),
                        ),
                    )
                    .add_stop(1.0, crate::theme::palette().accent_soft)
                    .into(),
            )),
            text_color: crate::theme::palette().accent_text,
            border: Border {
                radius: Radius::Full.px().into(),
                ..Default::default()
            },
            ..Default::default()
        },
        GlassButton::Prominent => button::Style {
            background: Some(Background::Color(tokens.prominent_fill)),
            text_color: Color::WHITE,
            border: Border {
                radius: Radius::Full.px().into(),
                ..Default::default()
            },
            ..Default::default()
        },
        GlassButton::Danger => button::Style {
            background: None,
            text_color: crate::theme::palette().error,
            border: Border {
                radius: Radius::Full.px().into(),
                ..Default::default()
            },
            ..Default::default()
        },
    };
    let overlay = match status {
        button::Status::Hovered => Some(Color::from_rgba(1.0, 1.0, 1.0, tokens.hover_alpha)),
        button::Status::Pressed => Some(Color::from_rgba(0.0, 0.0, 0.0, tokens.pressed_alpha)),
        _ => None,
    };
    if let Some(color) = overlay {
        let base = match style.background {
            Some(Background::Color(base)) => base,
            _ => Color::TRANSPARENT,
        };
        style.background = Some(Background::Color(over(base, color)));
    }
    if status == button::Status::Hovered {
        style.border.color = Color {
            a: 0.18,
            ..tokens.rim_light
        };
        style.border.width = 1.0;
    }
    style
}

fn over(background: Color, foreground: Color) -> Color {
    let alpha = foreground.a + background.a * (1.0 - foreground.a);
    if alpha <= f32::EPSILON {
        return Color::TRANSPARENT;
    }
    Color {
        r: (foreground.r * foreground.a + background.r * background.a * (1.0 - foreground.a))
            / alpha,
        g: (foreground.g * foreground.a + background.g * background.a * (1.0 - foreground.a))
            / alpha,
        b: (foreground.b * foreground.a + background.b * background.a * (1.0 - foreground.a))
            / alpha,
        a: alpha,
    }
}

pub fn text3(solid: Color) -> Color {
    if material::active() == Material::Glass {
        material::tokens().text3
    } else {
        solid
    }
}

pub fn sidebar_item_style(
    selected: bool,
    status: button::Status,
    solid: button::Style,
) -> button::Style {
    let mut style = button_style(
        if selected {
            GlassButton::Selected
        } else {
            GlassButton::Plain
        },
        status,
        solid,
    );
    if material::active() == Material::Glass {
        style.border.radius = Radius::Px8.px().into();
    }
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_button_style_returns_original_style() {
        let expected = button::Style {
            background: Some(Background::Color(Color::from_rgb8(1, 2, 3))),
            text_color: Color::WHITE,
            border: Border {
                radius: 7.0.into(),
                ..Default::default()
            },
            ..Default::default()
        };
        material::force_for_test(Material::Solid);
        assert_eq!(
            button_style(GlassButton::Plain, button::Status::Hovered, expected),
            expected
        );
        material::reset_for_test();
    }

    #[test]
    fn glass_hairline_fades_at_both_ends() {
        let stops = hairline_gradient().stops;
        let stops: Vec<_> = stops.into_iter().flatten().collect();
        assert_eq!(stops.len(), 4);
        assert_eq!(stops[0].color.a, 0.0);
        assert!((0.10..=0.12).contains(&stops[1].color.a));
        assert_eq!(stops[2].color.a, stops[1].color.a);
        assert_eq!(stops[3].color.a, 0.0);
        assert!(stops.windows(2).all(|pair| pair[0].offset < pair[1].offset));
    }

    #[test]
    fn glass_shell_accepts_transparent_chrome_and_content() {
        material::force_for_test(Material::Glass);
        let shell: Element<'_, ()> = glass_shell(
            Space::new()
                .height(Length::Fixed(crate::theme::TOPBAR_HEIGHT))
                .into(),
            Some(
                Space::new()
                    .width(Length::Fixed(crate::theme::RAIL_WIDTH))
                    .into(),
            ),
            Space::new().width(Length::Fill).height(Length::Fill).into(),
        );
        drop(shell);
        material::reset_for_test();
    }
}
