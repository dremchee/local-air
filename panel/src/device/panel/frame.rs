//! Frame pacing and the deadlines for waking an idle display.
use crate::{Egui, Pixel, Result};
use air_display::{screen::Mode, ui::gpu::Lcd};
use std::{
    thread::sleep,
    time::{Duration, Instant},
};

pub(super) struct FrameClock {
    next: Instant,
    preparation: Option<Instant>,
}

pub(super) struct Rendered {
    pub started: Instant,
    pub elapsed: Duration,
}

impl FrameClock {
    pub fn new() -> Self {
        Self {
            next: Instant::now(),
            preparation: None,
        }
    }

    pub fn preparation_due(&self) -> bool {
        self.preparation.is_some_and(|at| Instant::now() >= at)
    }

    pub fn animate(
        &self,
        ui: &mut Egui,
        lcd: &Lcd,
        start: Instant,
        due: bool,
        redraw: bool,
    ) -> bool {
        !lcd.held()
            && (redraw || due || Instant::now() >= self.next)
            && (ui.app.tick_ui(start.elapsed()) || ui.saver_animating())
    }

    pub fn draw(
        &mut self,
        lcd: &mut Lcd,
        ui: &mut Egui,
        pixels: &mut [Pixel],
    ) -> Result<Option<Rendered>> {
        let started = Instant::now();
        if !lcd.draw(ui, pixels)? {
            self.preparation = None;
            return Ok(None);
        }
        self.preparation = ui.preparation_interval().map(|delay| started + delay);
        Ok(Some(Rendered {
            started,
            elapsed: started.elapsed(),
        }))
    }

    pub fn pace(&mut self, ui: &Egui, started: Instant) {
        // Cap the continuous saver at 30 Hz. Short transitions are paced by DRM.
        self.next = if ui.app.screen.mode == Mode::Saver && ui.app.screen.prefs.eyes {
            started + Duration::from_micros(33_333)
        } else {
            Instant::now()
        };
    }

    pub fn wait_while_active(
        &self,
        ui: &Egui,
        lcd: &Lcd,
        installed: bool,
        redraw: bool,
        animate: bool,
    ) -> bool {
        // Do not schedule animations or retry presentation. Keep the collector,
        // maintenance API and explicit stop requests live.
        if lcd.held() {
            sleep(Duration::from_millis(50));
            return true;
        }
        // A saver transition can begin inside render(). Never sleep through
        // its first frame, even when tick_ui had no previous motion.
        let moving = installed && (ui.saver_animating() || ui.app.navigation.motion.animating());
        if moving || (animate || ui.app.touching()) && (redraw || animate) {
            let remaining = self.next.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                sleep(remaining);
            }
            return true;
        }
        false
    }

    pub fn idle_deadline(
        &self,
        mut deadline: Instant,
        ui: &Egui,
        start: Instant,
        deadlines: [Option<Instant>; 4],
        workers_busy: bool,
    ) -> Instant {
        if ui.app.installation_visible() {
            deadline = deadline.min(Instant::now() + Duration::from_millis(100));
        }
        if let Some(blink) = ui.app.next_caret_blink() {
            deadline = deadline.min(start + blink);
        }
        for at in deadlines.into_iter().flatten().chain(self.preparation) {
            deadline = deadline.min(at);
        }
        if ui.app.history.loading && !ui.app.touching() {
            deadline = deadline.min(Instant::now() + Duration::from_millis(16));
        }
        if workers_busy {
            deadline = deadline.min(Instant::now() + Duration::from_millis(30));
        }
        deadline
    }
}
