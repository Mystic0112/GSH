// Ported from clodfarm (github.com/matank001/clodfarm), MIT License, see third_party/clodfarm/LICENSE.
use super::{
    anim::Anim,
    backdrop::{Backdrop, ScreenState},
    camera::Camera,
    clawd,
};
use iced::advanced::image::{FilterMethod, Image};
use iced::widget::canvas;
use iced::{Color, Point, Rectangle, Size};

/// Imagem em coordenadas de mundo, com o zoom da câmera e pixel nítido (sem suavizar).
fn image(
    frame: &mut canvas::Frame,
    camera: Camera,
    rect_world: (f32, f32, f32, f32),
    handle: iced::widget::image::Handle,
) {
    let (x, y, w, h) = rect_world;
    let p = camera.to_screen(Point::new(x, y));
    frame.draw_image(
        Rectangle {
            x: p.x,
            y: p.y,
            width: w * camera.scale(),
            height: h * camera.scale(),
        },
        Image::new(handle).filter_method(FilterMethod::Nearest),
    );
}

/// Fundo do cenário: a pintura HD inteira, com os cultivos já compostos nela.
pub fn draw_backdrop(frame: &mut canvas::Frame, camera: Camera, backdrop: &Backdrop) {
    image(frame, camera, backdrop.bg_rect(), backdrop.bg());
}

/// Faixa da frente da fazenda: as árvores que passam por cima dos bichos.
pub fn draw_front(frame: &mut canvas::Frame, camera: Camera, backdrop: &Backdrop) {
    if let Some(fg) = backdrop.fg() {
        image(frame, camera, backdrop.fg_rect(), fg);
    }
}

/// Telas das ilhas do escritório: seis por ilha, 7 x 5 de mundo cada (`_island`).
/// `states[i]` é o estado do dono da ilha `i`; a tela acende só com ele trabalhando. `t` é o
/// relógio da cena: o código rola no relógio lento (`calm * 4 + k + row * 2`) e a tela de quem
/// espera pisca amarela 3 vezes por segundo, como no painter do Flutter.
pub fn draw_screens(
    frame: &mut canvas::Frame,
    camera: Camera,
    backdrop: &Backdrop,
    states: &[ScreenState],
    t: f32,
) {
    let scroll = (t * 4.0).floor().max(0.0) as usize;
    let blink = (t * 3.0).floor().max(0.0) as usize;
    for i in 0..states.len() {
        let Some((px, py)) = backdrop.plot_origin(i) else {
            continue;
        };
        let state = states.get(i).copied().unwrap_or(ScreenState::Off);
        for row in 0..2 {
            for k in 0..3 {
                let step = match state {
                    ScreenState::Working => scroll + k + row * 2,
                    ScreenState::Waiting => blink,
                    ScreenState::Off => 0,
                };
                let Some(handle) = backdrop.screen(i, step, state) else {
                    continue;
                };
                let x = px + 1.5 + k as f32 * 10.0;
                let y = py - 1.5 + row as f32 * 8.0;
                image(frame, camera, (x, y, 7.0, 5.0), handle);
            }
        }
    }
}

/// Arredonda para a grade HD (meio pixel de mundo), como o `_hx` do painter do Flutter.
fn hx(v: f32) -> f32 {
    (v * 2.0).round() / 2.0
}

/// Retângulo cheio em coordenadas de mundo, com alfa (`_rect` do painter).
fn world_rect(
    frame: &mut canvas::Frame,
    camera: Camera,
    (x, y, w, h): (f32, f32, f32, f32),
    argb: u32,
    alpha: f32,
) {
    let p = camera.to_screen(Point::new(x, y));
    let z = camera.scale();
    let [a, r, g, b] = argb.to_be_bytes();
    frame.fill_rectangle(
        p,
        Size::new(w * z, h * z),
        Color::from_rgba8(r, g, b, f32::from(a) / 255.0 * alpha.clamp(0.0, 1.0)),
    );
}

/// A poeirinha de nascer/sumir (`_puff`): a coluna de luz (sobe do chão ao nascer; ao sumir
/// encolhe e apaga) e o anel de poeira que abre e some.
pub fn draw_puffs(frame: &mut canvas::Frame, camera: Camera, anim: &Anim) {
    for puff in anim.puffs() {
        let k = puff.progress(anim.t());
        let s = if puff.mini { 0.6 } else { 1.0 };
        let a = 1.0 - k;
        let column = hx(20.0
            * s
            * if puff.born {
                (k * 4.0).min(1.0)
            } else {
                1.0 - k * 0.5
            });
        let width = (hx(3.0 * s * (1.0 - k))).max(0.5);
        if column > 0.0 {
            world_rect(
                frame,
                camera,
                (hx(puff.x - width / 2.0), hx(puff.y - column), width, column),
                if puff.born { 0xfffff3c4 } else { 0xffdfe8f4 },
                a * 0.7,
            );
        }
        let radius = (3.0 + k * 12.0) * s;
        let grain = hx((2.5 - 2.0 * k) * s).max(0.5);
        for i in 0..8 {
            let angle = i as f32 * std::f32::consts::FRAC_PI_4 + 0.4;
            let px = puff.x + angle.cos() * radius;
            let py = puff.y - 1.0 - k * 3.0 * s + angle.sin() * radius * 0.45;
            world_rect(
                frame,
                camera,
                (hx(px - grain / 2.0), hx(py - grain / 2.0), grain, grain),
                0xffeee4cc,
                a,
            );
        }
    }
}

/// A purpurina: estrelinhas que caem e piscam no fim da vida (`sparkles[k]` de 3,5 x 3,5).
pub fn draw_sparks(frame: &mut canvas::Frame, camera: Camera, anim: &Anim) {
    let z = camera.scale();
    for spark in anim.sparks() {
        if spark.life < 0.3 && ((spark.life * 20.0).floor() as i64).rem_euclid(2) == 1 {
            continue;
        }
        let p = camera.to_screen(Point::new(hx(spark.x - 1.75), hx(spark.y - 1.75)));
        frame.draw_image(
            Rectangle {
                x: p.x,
                y: p.y,
                width: 3.5 * z,
                height: 3.5 * z,
            },
            Image::new(clawd::sparkle(spark.k)).filter_method(FilterMethod::Nearest),
        );
    }
}
