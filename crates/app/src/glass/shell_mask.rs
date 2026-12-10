use iced::widget::canvas;
use iced::{Color, Point, Rectangle, Size, Theme};

use super::{material, over};

pub(super) struct ShellCornerMask {
    pub(super) radius: f32,
    pub(super) origin: Point,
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
