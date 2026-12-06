//! Opt-in do material Liquid Glass e tokens derivados do tema ativo.

use iced::Color;
use std::sync::{LazyLock, OnceLock, RwLock};

use crate::theme::{self, GshPalette, ThemeVariant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    Solid,
    Glass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassLevel {
    E1,
    E2,
    E3,
    E4,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassShadow {
    pub blur: f32,
    pub offset_y: f32,
    pub alpha: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassStop {
    pub position: f32,
    pub alpha: f32,
}

static ENV_GLASS: OnceLock<bool> = OnceLock::new();
static CACHED_TOKENS: LazyLock<RwLock<Option<(ThemeVariant, GshPalette, GlassTokens)>>> =
    LazyLock::new(|| RwLock::new(None));
#[cfg(test)]
static TEST_OVERRIDE: RwLock<Option<Material>> = RwLock::new(None);

pub fn active() -> Material {
    #[cfg(test)]
    let override_material = match TEST_OVERRIDE.read() {
        Ok(guard) => *guard,
        Err(poisoned) => *poisoned.into_inner(),
    };
    #[cfg(test)]
    if let Some(material) = override_material {
        return material;
    }
    if *ENV_GLASS.get_or_init(|| std::env::var("GSH_POC_GLASS").as_deref() == Ok("1")) {
        Material::Glass
    } else {
        Material::Solid
    }
}

#[cfg(test)]
pub fn force_for_test(material: Material) {
    match TEST_OVERRIDE.write() {
        Ok(mut guard) => *guard = Some(material),
        Err(poisoned) => *poisoned.into_inner() = Some(material),
    }
}

#[cfg(test)]
pub fn reset_for_test() {
    match TEST_OVERRIDE.write() {
        Ok(mut guard) => *guard = None,
        Err(poisoned) => *poisoned.into_inner() = None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassTokens {
    pub tint: Color,
    pub tint_alpha: f32,
    pub menu_alpha: f32,
    pub rim_width: f32,
    pub sheen_stop: f32,
    pub hover_alpha: f32,
    pub pressed_alpha: f32,
    pub rim_light: Color,
    pub rim_gradient: [GlassStop; 4],
    pub sheen: Color,
    pub text3: Color,
    pub focus_ring: Color,
    pub prominent_fill: Color,
    pub light_variant: bool,
    pub shadow_e1: GlassShadow,
    pub shadow_e2: GlassShadow,
    pub shadow_e3: GlassShadow,
    pub shadow_e4: GlassShadow,
}

impl GlassTokens {
    fn derive(variant: ThemeVariant, palette: GshPalette) -> Self {
        let (rim_light, rim_gradient, sheen, text3, focus_ring, prominent_fill, shadows) =
            match variant {
                ThemeVariant::Dark => (
                    Color::from_rgba(1.0, 1.0, 1.0, 0.18),
                    [
                        GlassStop {
                            position: 0.0,
                            alpha: 0.34,
                        },
                        GlassStop {
                            position: 0.35,
                            alpha: 0.07,
                        },
                        GlassStop {
                            position: 0.65,
                            alpha: 0.03,
                        },
                        GlassStop {
                            position: 1.0,
                            alpha: 0.16,
                        },
                    ],
                    Color::from_rgba(1.0, 1.0, 1.0, 0.10),
                    Color::from_rgb8(0xA0, 0xAA, 0xAD),
                    Color::from_rgba(0x0A as f32 / 255.0, 0x84 as f32 / 255.0, 1.0, 0.45),
                    Color::from_rgb8(0x00, 0x71, 0xE3),
                    [
                        GlassShadow {
                            blur: 2.0,
                            offset_y: 1.0,
                            alpha: 0.30,
                        },
                        GlassShadow {
                            blur: 24.0,
                            offset_y: 8.0,
                            alpha: 0.30,
                        },
                        GlassShadow {
                            blur: 32.0,
                            offset_y: 12.0,
                            alpha: 0.40,
                        },
                        GlassShadow {
                            blur: 48.0,
                            offset_y: 20.0,
                            alpha: 0.50,
                        },
                    ],
                ),
                ThemeVariant::Light => (
                    Color::from_rgba(0.0, 0.0, 0.0, 0.28),
                    [
                        GlassStop {
                            position: 0.0,
                            alpha: 0.10,
                        },
                        GlassStop {
                            position: 0.35,
                            alpha: 0.03,
                        },
                        GlassStop {
                            position: 0.65,
                            alpha: 0.03,
                        },
                        GlassStop {
                            position: 1.0,
                            alpha: 0.10,
                        },
                    ],
                    Color::from_rgba(1.0, 1.0, 1.0, 0.55),
                    Color::from_rgb8(0x56, 0x60, 0x63),
                    Color::from_rgba(0.0, 0x62 as f32 / 255.0, 0xCC as f32 / 255.0, 0.35),
                    Color::from_rgb8(0x00, 0x66, 0xCC),
                    [
                        GlassShadow {
                            blur: 2.0,
                            offset_y: 1.0,
                            alpha: 0.04,
                        },
                        GlassShadow {
                            blur: 24.0,
                            offset_y: 8.0,
                            alpha: 0.15,
                        },
                        GlassShadow {
                            blur: 32.0,
                            offset_y: 12.0,
                            alpha: 0.18,
                        },
                        GlassShadow {
                            blur: 48.0,
                            offset_y: 20.0,
                            alpha: 0.22,
                        },
                    ],
                ),
            };
        let [shadow_e1, shadow_e2, shadow_e3, shadow_e4] = shadows;
        Self {
            tint: palette.panel,
            tint_alpha: 0.72,
            menu_alpha: if variant == ThemeVariant::Dark {
                0.82
            } else {
                0.84
            },
            rim_width: 1.0,
            sheen_stop: 0.4,
            hover_alpha: 0.06,
            pressed_alpha: 0.08,
            rim_light,
            rim_gradient,
            sheen,
            text3,
            focus_ring,
            prominent_fill,
            light_variant: variant == ThemeVariant::Light,
            shadow_e1,
            shadow_e2,
            shadow_e3,
            shadow_e4,
        }
    }

    pub fn shadow(self, level: GlassLevel) -> GlassShadow {
        match level {
            GlassLevel::E1 => self.shadow_e1,
            GlassLevel::E2 => self.shadow_e2,
            GlassLevel::E3 => self.shadow_e3,
            GlassLevel::E4 => self.shadow_e4,
        }
    }
}

pub fn tokens() -> GlassTokens {
    let variant = theme::active();
    let palette = theme::palette();
    let cached = match CACHED_TOKENS.read() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some((cached_variant, cached_palette, tokens)) = *cached {
        if cached_variant == variant && cached_palette == palette {
            return tokens;
        }
    }
    drop(cached);
    let tokens = GlassTokens::derive(variant, palette);
    match CACHED_TOKENS.write() {
        Ok(mut guard) => *guard = Some((variant, palette, tokens)),
        Err(poisoned) => *poisoned.into_inner() = Some((variant, palette, tokens)),
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    fn composite(foreground: Color, alpha: f32, background: Color) -> Color {
        Color::from_rgb(
            foreground.r * alpha + background.r * (1.0 - alpha),
            foreground.g * alpha + background.g * (1.0 - alpha),
            foreground.b * alpha + background.b * (1.0 - alpha),
        )
    }

    #[test]
    fn proposed_glass_text_and_focus_contrast_passes_extreme_backgrounds() {
        for (variant, backgrounds) in [
            (
                ThemeVariant::Dark,
                [
                    Color::from_rgb8(0x0B, 0x0D, 0x12),
                    Color::from_rgb8(0x2A, 0x35, 0x50),
                    Color::from_rgb8(0x3A, 0x4A, 0x70),
                ],
            ),
            (
                ThemeVariant::Light,
                [
                    Color::from_rgb8(0xE8, 0xEC, 0xF4),
                    Color::from_rgb8(0x9F, 0xB4, 0xE0),
                    Color::from_rgb8(0x8F, 0xA3, 0xCC),
                ],
            ),
        ] {
            theme::set_active(variant);
            let p = theme::palette();
            let glass = GlassTokens::derive(variant, p);
            for background in backgrounds {
                let composed = composite(glass.tint, glass.tint_alpha, background);
                for text in [p.text, p.text2, glass.text3] {
                    assert!(theme::contrast_ratio(text, composed) >= 4.5);
                }
                let ring = theme::contrast_ratio(glass.focus_ring, composed);
                assert!(
                    ring >= 3.0,
                    "{variant:?} ring {ring} sobre {background:?} (tint {:?})",
                    glass.tint
                );
            }
        }
    }

    #[test]
    fn rim_gradient_stops_are_ordered_and_have_valid_alpha() {
        for variant in [ThemeVariant::Dark, ThemeVariant::Light] {
            theme::set_active(variant);
            let stops = GlassTokens::derive(variant, theme::palette()).rim_gradient;
            for (index, stop) in stops.iter().enumerate() {
                assert!((0.0..=1.0).contains(&stop.position));
                assert!((0.0..=1.0).contains(&stop.alpha));
                if index > 0 {
                    assert!(stops[index - 1].position < stop.position);
                }
            }
        }
    }
}
