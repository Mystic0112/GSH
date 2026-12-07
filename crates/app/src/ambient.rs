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
            let rgb = ambient_rgb(x as f32, y as f32, variant, base, blobs, centers);
            pixels.extend(rgb.into_iter().map(|channel| channel.round() as u8));
            pixels.push(255);
        }
    }
    Handle::from_rgba(WIDTH, HEIGHT, pixels)
}

/// Samples the same ambient image used by the glass shell at a window position.
/// Coordinates are logical pixels and follow the image widget's `Cover` fit.
pub fn sample(window_x: f32, window_y: f32, window: iced::Size) -> iced::Color {
    let variant = theme::active();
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
    let scale = (window.width / WIDTH as f32).max(window.height / HEIGHT as f32);
    let crop_x = (WIDTH as f32 * scale - window.width) * 0.5;
    let crop_y = (HEIGHT as f32 * scale - window.height) * 0.5;
    let source_x = ((window_x + 0.5 + crop_x) / scale - 0.5).clamp(0.0, WIDTH as f32 - 1.0);
    let source_y = ((window_y + 0.5 + crop_y) / scale - 0.5).clamp(0.0, HEIGHT as f32 - 1.0);
    let x0 = source_x.floor();
    let y0 = source_y.floor();
    let x1 = (x0 + 1.0).min(WIDTH as f32 - 1.0);
    let y1 = (y0 + 1.0).min(HEIGHT as f32 - 1.0);
    let tx = source_x - x0;
    let ty = source_y - y0;
    let [top_left, top_right, bottom_left, bottom_right] = [
        ambient_rgb(x0, y0, variant, base, blobs, centers),
        ambient_rgb(x1, y0, variant, base, blobs, centers),
        ambient_rgb(x0, y1, variant, base, blobs, centers),
        ambient_rgb(x1, y1, variant, base, blobs, centers),
    ];
    let mut rgb = [0.0; 3];
    let top = top_left
        .into_iter()
        .zip(top_right)
        .map(|(left, right)| left * (1.0 - tx) + right * tx);
    let bottom = bottom_left
        .into_iter()
        .zip(bottom_right)
        .map(|(left, right)| left * (1.0 - tx) + right * tx);
    for (value, (top, bottom)) in rgb.iter_mut().zip(top.zip(bottom)) {
        *value = (top * (1.0 - ty) + bottom * ty) / 255.0;
    }
    iced::Color::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn ambient_rgb(
    x: f32,
    y: f32,
    variant: ThemeVariant,
    base: [u8; 3],
    blobs: [[u8; 3]; 3],
    centers: [(f32, f32); 3],
) -> [f32; 3] {
    let u = x / (WIDTH - 1) as f32;
    let v = y / (HEIGHT - 1) as f32;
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
    for (channel, value) in rgb.iter_mut().enumerate() {
        let mixed = weights
            .iter()
            .zip(blobs.iter())
            .map(|(weight, color)| weight * color.get(channel).copied().map_or(0.0, f32::from))
            .sum::<f32>();
        *value = base.get(channel).copied().map_or(0.0, f32::from) * (1.0 - total) + mixed;
    }
    let px = x.round() as u32;
    let py = y.round() as u32;
    let noise =
        ((px.wrapping_mul(73) ^ py.wrapping_mul(151) ^ px.wrapping_mul(py * 3)) % 7) as f32 - 3.0;
    for value in &mut rgb {
        *value = (*value + noise).clamp(0.0, 255.0);
    }
    clamp_luminance(&mut rgb, variant);
    rgb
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
            for pixel in pixels.as_chunks::<4>().0 {
                let [r, g, b, _] = *pixel;
                let values = [r as f32, g as f32, b as f32];
                let lum = luminance(&values);
                assert!((min..=max).contains(&lum), "luminance {lum}");
            }
        }
    }
}
