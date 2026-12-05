use super::pix::Pix;
use super::{camera::Camera, layout::Rect, world::Prop};
use iced::advanced::image::{FilterMethod, Image};
use iced::widget::image::Handle;
use iced::{Color, Point, Rectangle, Size};
use std::sync::OnceLock;

/// Caminho em uma grade ortogonal; retornado sem o ponto inicial e com o destino.
/// As coordenadas estão em células, para manter a busca independente da UI.
pub fn pathfind(
    width: usize,
    height: usize,
    blocked: &[(usize, usize)],
    start: (usize, usize),
    goal: (usize, usize),
) -> Option<Vec<(usize, usize)>> {
    if width == 0
        || height == 0
        || start.0 >= width
        || start.1 >= height
        || goal.0 >= width
        || goal.1 >= height
        || blocked.contains(&start)
        || blocked.contains(&goal)
    {
        return None;
    }
    let mut previous = vec![None; width.checked_mul(height)?];
    let index = |(x, y): (usize, usize)| y * width + x;
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(start);
    *previous.get_mut(index(start))? = Some(start);
    while let Some((x, y)) = queue.pop_front() {
        if (x, y) == goal {
            break;
        }
        let neighbors = [
            x.checked_sub(1).map(|nx| (nx, y)),
            x.checked_add(1).filter(|nx| *nx < width).map(|nx| (nx, y)),
            y.checked_sub(1).map(|ny| (x, ny)),
            y.checked_add(1).filter(|ny| *ny < height).map(|ny| (x, ny)),
        ];
        for next in neighbors.into_iter().flatten() {
            let i = index(next);
            if previous.get(i).is_some_and(Option::is_some) || blocked.contains(&next) {
                continue;
            }
            *previous.get_mut(i)? = Some((x, y));
            queue.push_back(next);
        }
    }
    previous.get(index(goal))?.as_ref()?;
    let mut route = Vec::new();
    let mut at = goal;
    while at != start {
        route.push(at);
        at = previous.get(index(at)).copied().flatten()?;
    }
    route.reverse();
    Some(route)
}

/// Mascotes em passos lentos no cenário. A rota contorna os obstáculos do mundo.
pub fn hit(mode_farm: bool, play: Rect, world_point: Point) -> Option<Point> {
    if mode_farm {
        let dog_y = ((play.top + play.bottom) * 0.5) as f32;
        let chicken = Point::new(
            ((play.left + play.right) * 0.5) as f32,
            ((play.top + play.bottom) * 0.72) as f32,
        );
        if (world_point.x - chicken.x).abs() < 10.0 && (world_point.y - chicken.y).abs() < 9.0 {
            return Some(chicken);
        }
        let dog = Point::new(world_point.x, dog_y);
        (((world_point.x as f64) > play.left + (play.right - play.left) * 0.15)
            && ((world_point.x as f64) < play.right - (play.right - play.left) * 0.15)
            && (world_point.y - dog_y).abs() < 8.0)
            .then_some(dog)
    } else {
        let cat = Point::new(
            ((play.left + play.right) * 0.67) as f32,
            (play.bottom - 10.0) as f32,
        );
        ((world_point.x - cat.x).abs() < 10.0 && (world_point.y - cat.y).abs() < 8.0).then_some(cat)
    }
}

pub fn draw(
    frame: &mut iced::widget::canvas::Frame,
    mode_farm: bool,
    play: Rect,
    posts: &[Prop],
    camera: Camera,
    now: f32,
    heart: Option<Point>,
) {
    let cell = 12.0_f64;
    let cols = ((play.right - play.left) / cell).ceil().clamp(8.0, 128.0) as usize;
    let rows = ((play.bottom - play.top) / cell).ceil().clamp(8.0, 128.0) as usize;
    if mode_farm {
        let mut blocked = Vec::new();
        for post in posts {
            let x = ((post.x as f64 - play.left) / cell).floor().max(0.0) as usize;
            let y = ((post.y as f64 - play.top) / cell).floor().max(0.0) as usize;
            for dy in 0..2 {
                for dx in 0..3 {
                    let point = (x.saturating_add(dx), y.saturating_add(dy));
                    if point.0 < cols && point.1 < rows {
                        blocked.push(point);
                    }
                }
            }
        }
        let start = (cols / 5, rows / 2);
        let goal = (cols.saturating_mul(4) / 5, rows / 2);
        let route = pathfind(cols, rows, &blocked, start, goal).unwrap_or_default();
        let points = std::iter::once(start).chain(route).collect::<Vec<_>>();
        if !points.is_empty() {
            let span = points.len().saturating_sub(1) as f32;
            let phase = (now * 0.18).rem_euclid((span * 2.0).max(1.0));
            let (segment, t, reverse) = if phase <= span {
                (phase.floor() as usize, phase.fract(), false)
            } else {
                let back = span * 2.0 - phase;
                (back.floor() as usize, back.fract(), true)
            };
            let a = points.get(segment).copied().unwrap_or(start);
            let b = points.get(segment.saturating_add(1)).copied().unwrap_or(a);
            let (from, to) = if reverse { (b, a) } else { (a, b) };
            let dog = Point::new(
                (play.left as f32)
                    + (from.0 as f32 + (to.0 as f32 - from.0 as f32) * t) * cell as f32,
                (play.top as f32)
                    + (from.1 as f32 + (to.1 as f32 - from.1 as f32) * t) * cell as f32,
            );
            let step = (now * 5.5).floor() as usize % 2;
            draw_sprite(
                frame,
                camera,
                dog,
                PetKind::Dog,
                if step == 0 { 1 } else { 2 },
            );
        }
        let chicken = Point::new(
            (play.left + play.right) as f32 * 0.5 + (now * 0.7).sin() * 2.0,
            ((play.top + play.bottom) * 0.72) as f32,
        );
        let chicken_frame = if (now * 2.0).floor() as i32 % 5 == 0 {
            3
        } else {
            0
        };
        draw_sprite(frame, camera, chicken, PetKind::Chicken, chicken_frame);
    } else {
        let tail = if (now * 0.5).floor() as i32 % 4 == 0 {
            1
        } else {
            0
        };
        draw_sprite(
            frame,
            camera,
            Point::new(
                ((play.left + play.right) * 0.67) as f32,
                (play.bottom - 10.0) as f32,
            ),
            PetKind::Cat,
            tail,
        );
    }
    if let Some(heart) = heart {
        draw_heart(frame, camera, heart, now);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum PetKind {
    Dog,
    Chicken,
    Cat,
}

fn draw_sprite(
    frame: &mut iced::widget::canvas::Frame,
    camera: Camera,
    at: Point,
    kind: PetKind,
    pose: i32,
) {
    let at = camera.to_screen(at);
    let scale = camera.scale();
    let (sprite, width, height) = match kind {
        PetKind::Dog => (pet_frame(kind, pose), 22.0, 16.0),
        PetKind::Chicken => (pet_frame(kind, pose), 16.0, 16.0),
        PetKind::Cat => (pet_frame(kind, pose), 20.0, 14.0),
    };
    frame.draw_image(
        Rectangle {
            x: at.x - width * scale / 4.0,
            y: at.y - height * scale / 2.0,
            width: width * scale / 2.0,
            height: height * scale / 2.0,
        },
        Image::new(sprite).filter_method(FilterMethod::Nearest),
    );
}

fn pet_frame(kind: PetKind, frame: i32) -> Handle {
    static DOG: OnceLock<Vec<Handle>> = OnceLock::new();
    static CHICKEN: OnceLock<Vec<Handle>> = OnceLock::new();
    static CAT: OnceLock<Vec<Handle>> = OnceLock::new();
    let frames = match kind {
        PetKind::Dog => DOG.get_or_init(|| (0..4).map(|f| pet_image(kind, f)).collect()),
        PetKind::Chicken => CHICKEN.get_or_init(|| (0..4).map(|f| pet_image(kind, f)).collect()),
        PetKind::Cat => CAT.get_or_init(|| (0..2).map(|f| pet_image(kind, f)).collect()),
    };
    frames
        .get((frame.max(0) as usize) % frames.len().max(1))
        .map_or_else(|| pet_image(kind, 0), |handle| handle.clone())
}

fn pet_image(kind: PetKind, frame: i32) -> Handle {
    let (sprite, w, h) = match kind {
        PetKind::Dog => (dog(frame), 22, 16),
        PetKind::Chicken => (chicken(frame), 16, 16),
        PetKind::Cat => (cat(frame), 20, 14),
    };
    Handle::from_rgba(w, h, sprite.to_rgba())
}

fn dog(frame: i32) -> Pix {
    const FUR: u32 = 0xffc98a4b;
    const LIGHT: u32 = 0xffe3ad6e;
    const SHADE: u32 = 0xffa36a35;
    const EAR: u32 = 0xff6b4423;
    let mut p = Pix::new(22, 16);
    if frame == 3 {
        p.set(3, 6, FUR);
        p.set(2, 5, FUR);
        p.set(1, 5, LIGHT);
    } else {
        p.set(3, 6, FUR);
        p.set(3, 5, FUR);
        p.set(2, 4, LIGHT);
    }
    p.rect(4, 7, 11, 5, FUR);
    p.rect(5, 7, 9, 1, LIGHT);
    p.rect(5, 11, 9, 1, SHADE);
    p.rect(13, 3, 6, 6, FUR);
    p.rect(14, 3, 4, 1, LIGHT);
    p.rect(18, 6, 3, 3, LIGHT);
    p.rect(13, 3, 2, 5, EAR);
    p.rect(13, 9, 3, 1, 0xffe0533f);
    for (i, x) in [4, 7, 11, 14].into_iter().enumerate() {
        let raised = (frame == 1 && i % 2 == 0) || (frame == 2 && i % 2 == 1);
        p.rect(x, 12, 2, if raised { 1 } else { 2 }, SHADE);
    }
    p.outline(0xff3a2414);
    p.set(20, 6, 0xff231815);
    p.set(16, 5, 0xff231815);
    p
}

fn chicken(frame: i32) -> Pix {
    const WHITE: u32 = 0xfff4f1e8;
    const SHADE: u32 = 0xffd6cfbf;
    const RED: u32 = 0xffe0533f;
    const BEAK: u32 = 0xfff2b43a;
    let mut p = Pix::new(16, 16);
    p.oval_fn(7.0, 9.0, 4.5, 3.2, |_, _, _, _| WHITE);
    p.rect(2, 5, 2, 4, WHITE);
    p.rect(4, 11, 6, 1, SHADE);
    p.rect(5, 8, 3, 2, SHADE);
    let peck = frame == 3;
    let (hx, hy) = if peck { (10, 8) } else { (9, 3) };
    p.rect(hx, hy, 3, 4, WHITE);
    for (x, raised) in [(6, frame == 1), (8, frame == 2)] {
        p.rect(x, 12, 1, if raised { 1 } else { 2 }, BEAK);
    }
    p.outline(0xff4a3a2a);
    p.set(hx, hy - 1, RED);
    p.set(hx + 1, hy - 1, RED);
    p.set(hx + 3, hy + 1, BEAK);
    p.set(hx + 2, hy + 3, RED);
    p.set(hx + 2, hy + 1, 0xff231815);
    p
}

fn cat(frame: i32) -> Pix {
    const FUR: u32 = 0xff8f949e;
    const LIGHT: u32 = 0xffb9bdc6;
    const DARK: u32 = 0xff5d626c;
    let mut p = Pix::new(20, 14);
    p.oval_fn(11.0, 8.0, 7.0, 3.6, |_, _, _, _| FUR);
    p.rect(7, 5, 8, 1, LIGHT);
    p.oval_fn(5.0, 7.5, 3.4, 3.0, |_, _, _, _| FUR);
    p.rect(3, 3, 2, 2, FUR);
    p.rect(6, 3, 2, 2, FUR);
    p.rect(6, 11, 10, 1, DARK);
    if frame == 1 {
        p.set(17, 10, DARK);
        p.set(18, 9, DARK);
        p.set(18, 8, LIGHT);
    } else {
        p.set(17, 11, DARK);
        p.set(18, 11, LIGHT);
    }
    for x in [9, 12, 15] {
        p.rect(x, 6, 1, 2, DARK);
    }
    p.outline(0xff3a3d45);
    p.set(4, 4, 0xffe7a3a8);
    p.set(7, 4, 0xffe7a3a8);
    p.rect(3, 8, 2, 1, 0xff231815);
    p.rect(6, 8, 2, 1, 0xff231815);
    p
}

fn draw_heart(frame: &mut iced::widget::canvas::Frame, camera: Camera, at: Point, now: f32) {
    let p = camera.to_screen(Point::new(at.x, at.y - 13.0 - now.sin().abs() * 3.0));
    let z = camera.scale().max(1.0);
    let color = Color::from_rgb8(224, 83, 110);
    frame.fill_rectangle(
        Point::new(p.x - 2.0 * z, p.y),
        Size::new(4.0 * z, 3.0 * z),
        color,
    );
    frame.fill_rectangle(
        Point::new(p.x - 3.0 * z, p.y + z),
        Size::new(6.0 * z, 2.0 * z),
        color,
    );
    frame.fill_rectangle(
        Point::new(p.x - z, p.y + 3.0 * z),
        Size::new(2.0 * z, z),
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::pathfind;

    #[test]
    fn pet_path_routes_around_obstacles_and_reaches_goal() {
        let route = pathfind(5, 5, &[(2, 1), (2, 2), (2, 3)], (0, 2), (4, 2));
        assert!(route.is_some());
        let route = route.unwrap_or_default();
        assert_eq!(route.last().copied(), Some((4, 2)));
        assert!(route
            .iter()
            .all(|point| ![(2, 1), (2, 2), (2, 3)].contains(point)));
    }

    #[test]
    fn pet_path_rejects_blocked_or_out_of_bounds_goals() {
        assert_eq!(pathfind(3, 3, &[(2, 2)], (0, 0), (2, 2)), None);
        assert_eq!(pathfind(3, 3, &[], (0, 0), (3, 2)), None);
    }
}
