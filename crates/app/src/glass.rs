//! Componentes T1 da POC. A seleção de material fica concentrada aqui.

use iced::gradient::Linear;
use iced::widget::{button, container, stack, Space};
use iced::{Background, Border, Color, Element, Length, Shadow, Theme, Vector};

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
            color: tokens.rim_light,
            width: tokens.rim_width,
            radius: radius.into(),
        },
        shadow: shadow(level),
        ..Default::default()
    }
}

fn sheen_style(radius: f32) -> container::Style {
    let tokens = material::tokens();
    let clear = Color {
        a: 0.0,
        ..tokens.sheen
    };
    let gradient = Linear::new(iced::Radians::from(std::f32::consts::FRAC_PI_2))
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
    container(stack![base, sheen, content])
        .width(Length::Fill)
        .height(Length::Fill)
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
        container(
            Space::new()
                .width(Length::Fill)
                .height(Length::Fixed(material::tokens().rim_width))
        )
        .width(Length::Fill)
        .height(Length::Fixed(material::tokens().rim_width))
        .align_y(iced::alignment::Vertical::Bottom)
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(material::tokens().rim_light)),
            ..Default::default()
        }),
    ])
    .width(Length::Fill)
    .height(Length::Fixed(crate::theme::TOPBAR_HEIGHT))
    .into();
    panel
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
            background: Some(Background::Color(crate::theme::palette().accent_soft)),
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
}
