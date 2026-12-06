//! Fundo ambiente rasterizado para a POC de vidro.

use iced::widget::image::Handle;
use std::sync::OnceLock;

use crate::theme::{self, ThemeVariant};

const WIDTH: u32 = 256;
const HEIGHT: u32 = 160;
static DARK: OnceLock<Handle> = OnceLock::new();
static LIGHT: OnceLock<Handle> = OnceLock::new();

pub fn handle() -> Handle {
    match theme::active() {
        ThemeVariant::Dark => DARK.get_or_init(|| generate(ThemeVariant::Dark)).clone(),
        ThemeVariant::Light => LIGHT.get_or_init(|| generate(ThemeVariant::Light)).clone(),
    }
}

fn generate(variant: ThemeVariant) -> Handle {
    let (base, blobs): ([u8; 3], [[u8; 3]; 3]) = match variant {
        ThemeVariant::Dark => (
            [0x0B, 0x0D, 0x12],
            [[0x2A, 0x35, 0x50], [0x3A, 0x4A, 0x70], [0x1E, 0x3A, 0x5F]],
        ),
        ThemeVariant::Light => (
            [0xE8, 0xEC, 0xF4],
            [[0x9F, 0xB4, 0xE0], [0xB9, 0xC8, 0xEE], [0xA6, 0xD0, 0xE8]],
        ),
    };
    let centers = [(0.20_f32, 0.28_f32), (0.78, 0.36), (0.54, 0.84)];
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let u = x as f32 / (WIDTH - 1) as f32;
            let v = y as f32 / (HEIGHT - 1) as f32;
            let mut weights = [0.0_f32; 3];
            for (index, (cx, cy)) in centers.iter().enumerate() {
                let dx = (u - cx) / 0.42;
                let dy = (v - cy) / 0.40;
                if let Some(weight) = weights.get_mut(index) {
                    *weight = (-2.0 * (dx * dx + dy * dy)).exp() * 0.52;
                }
            }
            let total = weights.iter().sum::<f32>().min(0.88);
            let mut rgb = [0.0_f32; 3];
            for channel in 0..3 {
                let mixed = weights
                    .iter()
                    .zip(blobs.iter())
                    .map(|(weight, color)| {
                        weight * color.get(channel).copied().map_or(0.0, f32::from)
                    })
                    .sum::<f32>();
                if let Some(value) = rgb.get_mut(channel) {
                    *value =
                        base.get(channel).copied().map_or(0.0, f32::from) * (1.0 - total) + mixed;
                }
            }
            let noise = ((x.wrapping_mul(73) ^ y.wrapping_mul(151) ^ x.wrapping_mul(y * 3)) % 7)
                as f32
                - 3.0;
            for value in &mut rgb {
                *value = (*value + noise).clamp(0.0, 255.0);
            }
            clamp_luminance(&mut rgb, variant);
            pixels.extend(rgb.into_iter().map(|channel| channel.round() as u8));
            pixels.push(255);
        }
    }
    Handle::from_rgba(WIDTH, HEIGHT, pixels)
}

fn srgb_linear(value: f32) -> f32 {
    let value = value / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(rgb: &[f32; 3]) -> f32 {
    let [red, green, blue] = rgb;
    0.2126 * srgb_linear(*red) + 0.7152 * srgb_linear(*green) + 0.0722 * srgb_linear(*blue)
}

fn clamp_luminance(rgb: &mut [f32; 3], variant: ThemeVariant) {
    let light = variant == ThemeVariant::Light;
    let lum = luminance(rgb);
    let limit = if light { 0.365 } else { 0.067 };
    if (light && lum < limit) || (!light && lum > limit) {
        let target = if light { limit } else { limit * 0.99 };
        let scale = target / lum.max(f32::EPSILON);
        for value in rgb.iter_mut() {
            let linear = srgb_linear(*value);
            let scaled = (linear * scale).clamp(0.0, 1.0);
            *value = if scaled <= 0.0031308 {
                scaled * 12.92 * 255.0
            } else {
                (1.055 * scaled.powf(1.0 / 2.4) - 0.055) * 255.0
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambient_dimensions_and_luminance_stay_within_variant_limits() {
        for (variant, min, max) in [
            (ThemeVariant::Dark, 0.0, 0.067),
            (ThemeVariant::Light, 0.36, 1.0),
        ] {
            theme::set_active(variant);
            let handle = generate(variant);
            let Handle::Rgba {
                width,
                height,
                pixels,
                ..
            } = handle
            else {
                panic!("RGBA handle expected");
            };
            assert_eq!((width, height), (WIDTH, HEIGHT));
            assert_eq!(pixels.len(), (WIDTH * HEIGHT * 4) as usize);
            for pixel in pixels.chunks_exact(4) {
                let Some(rgb) = pixel.get(..3) else {
                    panic!("RGBA pixel expected");
                };
                let Some(rgb) = <&[u8; 3]>::try_from(rgb).ok() else {
                    panic!("RGB pixel expected");
                };
                let values = rgb.map(|channel| channel as f32);
                let lum = luminance(&values);
                assert!((min..=max).contains(&lum), "luminance {lum}");
            }
        }
    }
}
