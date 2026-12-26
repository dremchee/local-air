//! Draw on the window buffer after scaling, never on a cached display frame.
use air_display::{input::geometry::Point, touch::Pointer, SIDE};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Contact {
    point: Option<Point>,
    released: Option<Duration>,
}

const FADE: Duration = Duration::from_millis(240);

impl Contact {
    pub fn input(&mut self, input: Pointer, now: Duration) {
        match input {
            Pointer::Down(p) | Pointer::Move(p) => {
                self.point = Some(p);
                self.released = None;
            }
            Pointer::Up(p) => {
                self.point = Some(p);
                self.released = Some(now);
            }
            Pointer::Cancel => *self = Self::default(),
        }
    }

    pub fn fading(&self) -> bool {
        self.released.is_some()
    }

    pub fn draw(&mut self, pixels: &mut [u32], width: usize, display: [usize; 4], now: Duration) {
        let Some(p) = self.point else { return };
        let elapsed = self
            .released
            .map_or(Duration::ZERO, |t| now.saturating_sub(t));
        if elapsed >= FADE {
            *self = Self::default();
            return;
        }
        let [left, top, side, _] = display;
        let zoom = side as f32 / SIDE as f32;
        let fade = 1. - elapsed.as_secs_f32() / FADE.as_secs_f32();
        let radius = (20. + 12. * (1. - fade)) * zoom;
        let (cx, cy) = (p.x * zoom, p.y * zoom);
        let range = |center: f32| {
            let outer = radius + 3. * zoom + 1.;
            (center - outer).floor() as usize..side.min((center + outer).ceil() as usize)
        };
        for y in range(cy) {
            for x in range(cx) {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let edge = |r: f32| (r + 0.5 - d).clamp(0., 1.);
                let white = (0.85 * edge(radius) - 0.66 * edge(radius - 2. * zoom)) * fade;
                let shadow = 0.45 * (edge(radius + 2. * zoom) - edge(radius)) * fade;
                let pixel = &mut pixels[(top + y) * width + left + x];
                let [b, g, r, _] = pixel.to_le_bytes();
                let blend = |v: u8| (v as f32 * (1. - white - shadow) + 255. * white).round() as u8;
                *pixel = u32::from_le_bytes([blend(b), blend(g), blend(r), 0]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_a_drag_clips_to_lcd_and_finishes_the_release() {
        let mut touch = Contact::default();
        let mut pixels = vec![0; 400 * 400];
        let display = [20, 20, 360, 360];
        let now = Duration::ZERO;
        touch.input(Pointer::button(360., 360., true), now);
        touch.draw(&mut pixels, 400, display, now);
        assert_ne!(pixels[200 * 400 + 200], 0);
        pixels.fill(0);
        touch.input(
            Pointer::Move(air_display::input::geometry::point(719., 0.)),
            now,
        );
        touch.draw(&mut pixels, 400, display, now);
        assert_eq!(pixels[200 * 400 + 200], 0);
        assert_ne!(pixels[20 * 400 + 379], 0);
        assert_eq!(pixels[20 * 400 + 380], 0);
        assert_eq!(pixels[19 * 400 + 379], 0);
        touch.input(Pointer::button(719., 0., false), now);
        pixels.fill(0);
        touch.draw(&mut pixels, 400, display, FADE / 2);
        assert_ne!(pixels[20 * 400 + 379], 0);
        pixels.fill(0);
        touch.draw(&mut pixels, 400, display, FADE);
        assert!(!touch.fading());
        assert!(pixels.iter().all(|n| *n == 0));
    }
}
