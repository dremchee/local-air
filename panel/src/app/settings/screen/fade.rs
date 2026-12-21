//! Fade through black so a transition never needs a second full LCD buffer.
use super::{Duration, Mode, Screen};

const BLACK: f32 = 0.4;
const ENTER: f32 = 0.46;
const EXIT: f32 = 0.30;

pub(super) struct Fade {
    position: f32,
    last: Option<Duration>,
}

impl Screen {
    pub fn show_saver(&mut self) {
        if self.mode == Mode::Saver {
            return;
        }
        let position = if self.mode == Mode::Off {
            BLACK
        } else {
            self.fade.as_ref().map_or(0., |fade| fade.position)
        };
        self.mode = Mode::Saver;
        self.fade = Some(Fade {
            position,
            last: None,
        });
    }

    pub(crate) fn wake_touch(&mut self, now: Duration) {
        let saver = self.mode == Mode::Saver;
        let position = self.fade.as_ref().map_or(1., |fade| fade.position);
        self.touch(now);
        self.wake(now);
        if saver && !now.is_zero() && position > 0. {
            self.fade = Some(Fade {
                position,
                last: Some(now),
            });
        }
    }

    pub(crate) fn fading(&self) -> bool {
        self.fade.is_some()
    }

    /// The logical mode already owns input. Only the visible page switches at black.
    pub(crate) fn visible_frame(&mut self, now: Duration) -> (Mode, f32) {
        let Some(fade) = &mut self.fade else {
            return (self.mode, 1.);
        };
        // Untimed host snapshots use the final frame.
        if self.mode == Mode::Off || now.is_zero() {
            self.fade = None;
            return (self.mode, 1.);
        }
        let dt = now
            .saturating_sub(fade.last.replace(now).unwrap_or(now))
            .as_secs_f32();
        fade.position += if self.mode == Mode::Saver {
            dt / ENTER
        } else {
            -dt / EXIT
        };
        let v = fade.position;
        if (v >= 1. && self.mode == Mode::Saver) || (v <= 0. && self.mode == Mode::Active) {
            self.fade = None;
            return (self.mode, 1.);
        }
        let (mode, k) = if v < BLACK {
            (Mode::Active, 1. - v / BLACK)
        } else {
            (Mode::Saver, (v - BLACK) / (1. - BLACK))
        };
        (mode, k * k * (3. - 2. * k))
    }
}
