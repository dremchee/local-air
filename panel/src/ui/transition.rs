//! Slides between pages. The last shown frame is kept and moved out while
//! the new page moves in from the side. The new page is drawn once and
//! reused for the rest of the slide while it stays the same.
use super::{Egui, SIDE};

/// What a shrunk page leaves uncovered.
const BACKGROUND: Pixel = crate::ui::PANEL_BACKGROUND;
use crate::{app::App, nav::Page, screen::Effect, Pixel};
use std::time::{Duration, Instant};

/// Longest first frame the slide waits for before it starts moving.
const MAX_DELAY: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(super) struct Frame {
    pixels: Vec<Pixel>,
    under_offer: Vec<Pixel>,
    start: Option<Duration>,
    next: Vec<Pixel>,
    next_key: Option<Key>,
}

/// What the kept new page depends on.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    start: Duration,
    page: Page,
    scroll: f32,
    mode: crate::screen::Mode,
    power: crate::system::Power,
    save_error: bool,
}

impl Frame {
    fn slide(&self, app: &App, pixels: &mut [Pixel], t: f32, back: bool) {
        let motion = &app.navigation.motion;
        let first = motion.fixed_top * SIDE;
        pixels[..first].copy_from_slice(&self.next[..first]);
        slide(
            app.screen.prefs.effect,
            &mut pixels[first..],
            &self.next[first..],
            &self.pixels[first..],
            t,
            back,
            motion.transition_rise(),
        );
    }
}

impl Egui {
    // Paint after composing the pages. Keep the covered strip for the next
    // slide so the old frame never carries a second copy of the button.
    pub(super) fn paint_offer(&mut self, app: &App, pixels: &mut [Pixel]) {
        self.transition.under_offer.clear();
        if app.installation_visible() {
            let first = crate::web::installation::OVERLAY_TOP as usize * SIDE;
            self.transition
                .under_offer
                .extend_from_slice(&pixels[first..]);
            self.raster_strip(pixels, |ui, p| ui.installation_entry(app, p));
        }
    }

    /// Keeps the frame still on screen when a new slide begins.
    pub(super) fn capture_transition(&mut self, app: &App, pixels: &[Pixel]) {
        let Some((_, start, _)) = app.navigation.motion.transition() else {
            self.transition.start = None;
            self.transition.next_key = None;
            return;
        };
        if self.transition.start != Some(start) {
            self.transition.start = Some(start);
            self.transition.next_key = None;
            self.transition.pixels.clear();
            let split = pixels.len() - self.transition.under_offer.len();
            self.transition.pixels.extend_from_slice(&pixels[..split]);
            self.transition
                .pixels
                .extend_from_slice(&self.transition.under_offer);
        }
    }

    fn transition_key(&self, app: &App) -> Option<Key> {
        let start = self.transition.start?;
        Some(Key {
            start,
            page: app.navigation.page,
            scroll: app.navigation.scroll,
            mode: app.screen.mode,
            power: app.power,
            save_error: app.screen.save_error,
        })
    }

    /// Composes the slide from the kept new page, without drawing it again.
    pub(super) fn reuse_transition(&self, app: &App, pixels: &mut [Pixel]) -> bool {
        let Some((t, _, back)) = app.navigation.motion.transition() else {
            return false;
        };
        if self.transition.next_key.is_none()
            || self.transition.next_key != self.transition_key(app)
        {
            return false;
        }
        self.transition.slide(app, pixels, t, back);
        true
    }

    /// Keeps the freshly drawn new page and moves it in. When it is the
    /// first one of the slide, the slide starts after the time it took.
    pub(super) fn compose_transition(
        &mut self,
        app: &mut App,
        pixels: &mut [Pixel],
        began: Instant,
    ) {
        let Some(key) = self.transition_key(app) else {
            return;
        };
        if self.transition.pixels.len() != pixels.len() {
            return;
        }
        let first = self
            .transition
            .next_key
            .is_none_or(|k| k.start != key.start);
        self.transition.next.clear();
        self.transition.next.extend_from_slice(pixels);
        let mut key = key;
        if first {
            let delay = began.elapsed().min(MAX_DELAY);
            app.navigation.motion.delay_transition(delay);
            key.start += delay;
            self.transition.start = Some(key.start);
        }
        self.transition.next_key = Some(key);
        let Some((t, _, back)) = app.navigation.motion.transition() else {
            return;
        };
        self.transition.slide(app, pixels, t, back);
    }
}

/// Writes `new` brought in by `t` of the turn over `old`: from the right, or
/// from the left when going back.
fn slide(
    effect: Effect,
    out: &mut [Pixel],
    new: &[Pixel],
    old: &[Pixel],
    t: f32,
    back: bool,
    rise: Option<bool>,
) {
    let offset = ((1. - t.clamp(0., 1.)) * SIDE as f32).round() as usize;
    if let Some(rising) = rise {
        // A keyboard page pushes the other one up as it rises, and pulls it
        // back down as it falls, like the offset keypad.
        let shift = SIDE - offset;
        let (top, bottom, split) = if rising {
            (&old[shift * SIDE..], new, SIDE - shift)
        } else {
            (&new[(SIDE - shift) * SIDE..], old, shift)
        };
        out[..split * SIDE].copy_from_slice(&top[..split * SIDE]);
        out[split * SIDE..].copy_from_slice(&bottom[..(SIDE - split) * SIDE]);
        return;
    }
    let new = |y: usize| &new[y * SIDE..(y + 1) * SIDE];
    let old = |y: usize| &old[y * SIDE..(y + 1) * SIDE];
    if back {
        super::effect::frame(effect, out, &new, &old, offset, BACKGROUND);
    } else {
        super::effect::frame(effect, out, &old, &new, SIDE - offset, BACKGROUND);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Preview;

    #[test]
    fn a_keyboard_rises_from_below_and_falls_back() {
        let side = SIDE;
        let page = |v: u8| vec![[v; 4]; side * side];
        let (keys, list) = (page(9), page(1));
        let mut out = page(0);
        slide(
            Effect::Cover,
            &mut out,
            &keys,
            &list,
            0.25,
            false,
            Some(true),
        );
        let quarter = side / 4;
        // The list moved up a quarter, the keyboard fills the bottom quarter.
        assert_eq!(out[(side - quarter - 1) * side], [1; 4]);
        assert_eq!(out[(side - quarter) * side], [9; 4]);
        slide(
            Effect::Cover,
            &mut out,
            &list,
            &keys,
            0.25,
            true,
            Some(false),
        );
        // Falling: the list comes down from the top over a quarter.
        assert_eq!(out[(quarter - 1) * side], [1; 4]);
        assert_eq!(out[quarter * side], [9; 4]);
    }

    #[test]
    fn pages_slide_in_from_the_side_they_belong_to() {
        let frame = |v: u8| vec![[v; 4]; SIDE * SIDE];
        let old = frame(1);
        let column = |px: &[Pixel], x: usize| px[SIDE * 7 + x][0];
        let mut next = frame(2);
        next[SIDE * 7] = [3; 4];
        let mut forward = frame(0);
        slide(Effect::Slide, &mut forward, &next, &old, 0.25, false, None);
        assert_eq!(column(&forward, 0), 1);
        assert_eq!(column(&forward, 539), 1);
        assert_eq!(column(&forward, 540), 3);
        assert_eq!(column(&forward, 719), 2);
        let mut back = frame(0);
        slide(Effect::Slide, &mut back, &next, &old, 0.25, true, None);
        assert_eq!(column(&back, 0), 2);
        assert_eq!(column(&back, 179), 2);
        assert_eq!(column(&back, 180), 1);
        let mut done = frame(0);
        slide(Effect::Slide, &mut done, &next, &old, 1., false, None);
        assert_eq!(done, next);
    }

    #[test]
    fn closing_a_dialog_retraces_the_opening_frames_for_every_effect() {
        let parent = vec![[130, 110, 90, 255]; SIDE * SIDE];
        let dialog = vec![[80, 60, 40, 255]; SIDE * SIDE];
        let mut opening = vec![[0; 4]; SIDE * SIDE];
        let mut closing = opening.clone();
        for effect in crate::screen::EFFECTS {
            for t in [0.25, 0.5, 0.75] {
                slide(effect, &mut opening, &dialog, &parent, t, false, None);
                slide(effect, &mut closing, &parent, &dialog, 1. - t, true, None);
                assert!(opening == closing, "{effect:?} at {t}");
                let edge = (SIDE as f32 * (1. - t)) as usize;
                assert_ne!(closing[edge - 1], dialog[0]);
                assert_eq!(closing[edge], dialog[0]);
            }
        }
    }

    #[test]
    fn a_slide_starts_from_the_shown_frame_and_leaves_no_trace() {
        use crate::nav::Page;
        let mut ui = Preview::new().unwrap();
        let pages = [
            Page::Quick,
            Page::Menu,
            Page::Location(crate::location::View::List),
            Page::Screen,
            Page::Web,
            Page::DateTime(crate::datetime::View::Main),
            Page::Menu,
            Page::Sensors,
            Page::Pm25,
            Page::Sensors,
        ];
        let mut shown = vec![[0; 4]; SIDE * SIDE];
        ui.app.navigation.page = pages[0];
        ui.render(&mut shown).unwrap();
        let mut now = Duration::from_secs(1);
        for pair in pages.windows(2) {
            let old = shown.clone();
            ui.app.navigation.motion.now = now;
            ui.app.navigation.motion.page(pair[0], pair[1], false);
            ui.app.navigation.page = pair[1];
            ui.render(&mut shown).unwrap();
            assert!(
                ui.app.navigation.motion.transition().is_some(),
                "{:?}",
                pair[1]
            );
            assert!(shown == old, "{:?}", pair[1]);
            let (_, start, _) = ui.app.navigation.motion.transition().unwrap();
            ui.app.navigation.motion.now = start + Duration::from_millis(90);
            let mut middle = vec![[0; 4]; SIDE * SIDE];
            ui.render(&mut middle).unwrap();
            let (t, _, back) = ui.app.navigation.motion.transition().unwrap();
            now = start + Duration::from_millis(400);
            ui.app.navigation.motion.now = now;
            ui.render(&mut shown).unwrap();
            let mut fresh = vec![[0; 4]; SIDE * SIDE];
            ui.render(&mut fresh).unwrap();
            assert!(shown == fresh, "{:?}", pair[1]);
            let mut expected = vec![[0; 4]; SIDE * SIDE];
            slide(Effect::Slide, &mut expected, &fresh, &old, t, back, None);
            assert!(middle == expected, "{:?}", pair[1]);
        }
    }
}
