//! Slides between pages. The last shown frame is kept and moved out while
//! the new page, rendered as usual, moves in from the side.
use super::{Egui, SIDE};
use crate::Pixel;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Frame {
    pixels: Vec<Pixel>,
    start: Option<Duration>,
}

impl Egui {
    /// Keeps the frame still on screen when a new slide begins.
    pub(super) fn capture_transition(&mut self, pixels: &[Pixel]) {
        let Some((_, start, _)) = self.nav.motion.transition() else {
            self.transition.start = None;
            return;
        };
        if self.transition.start != Some(start) {
            self.transition.start = Some(start);
            self.transition.pixels.clear();
            self.transition.pixels.extend_from_slice(pixels);
        }
    }

    pub(super) fn compose_transition(&self, pixels: &mut [Pixel]) {
        let Some((t, start, back)) = self.nav.motion.transition() else {
            return;
        };
        if self.transition.start != Some(start) || self.transition.pixels.len() != pixels.len() {
            return;
        }
        slide(pixels, &self.transition.pixels, t, back);
    }
}

/// Moves `new` in by `t` of the width over `old`: from the right, or from
/// the left when going back.
fn slide(new: &mut [Pixel], old: &[Pixel], t: f32, back: bool) {
    let offset = ((1. - t.clamp(0., 1.)) * SIDE as f32).round() as usize;
    if offset == 0 {
        return;
    }
    let keep = SIDE - offset;
    for (row, old) in new.chunks_exact_mut(SIDE).zip(old.chunks_exact(SIDE)) {
        if back {
            row.copy_within(offset.., 0);
            row[keep..].copy_from_slice(&old[..offset]);
        } else {
            row.copy_within(..keep, offset);
            row[..offset].copy_from_slice(&old[keep..]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_slide_in_from_the_side_they_belong_to() {
        let frame = |v: u8| vec![[v; 4]; SIDE * SIDE];
        let old = frame(1);
        let column = |px: &[Pixel], x: usize| px[SIDE * 7 + x][0];
        let mut next = frame(2);
        next[SIDE * 7] = [3; 4];
        let mut forward = next.clone();
        slide(&mut forward, &old, 0.25, false);
        assert_eq!(column(&forward, 0), 1);
        assert_eq!(column(&forward, 539), 1);
        assert_eq!(column(&forward, 540), 3);
        assert_eq!(column(&forward, 719), 2);
        let mut back = next.clone();
        slide(&mut back, &old, 0.25, true);
        assert_eq!(column(&back, 0), 2);
        assert_eq!(column(&back, 179), 2);
        assert_eq!(column(&back, 180), 1);
        let mut done = next.clone();
        slide(&mut done, &old, 1., false);
        assert_eq!(done, next);
    }

    #[test]
    fn a_slide_starts_from_the_shown_frame_and_leaves_no_trace() {
        use crate::nav::Page;
        let mut ui = Egui::new().unwrap();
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
        ui.nav.page = pages[0];
        ui.render(&mut shown).unwrap();
        let mut now = Duration::from_secs(1);
        for pair in pages.windows(2) {
            let old = shown.clone();
            ui.nav.motion.now = now;
            ui.nav.motion.page(pair[0], pair[1], false);
            ui.nav.page = pair[1];
            ui.render(&mut shown).unwrap();
            assert!(ui.nav.motion.transition().is_some(), "{:?}", pair[1]);
            assert!(shown == old, "{:?}", pair[1]);
            now += Duration::from_millis(400);
            ui.nav.motion.now = now;
            ui.render(&mut shown).unwrap();
            let mut fresh = vec![[0; 4]; SIDE * SIDE];
            ui.render(&mut fresh).unwrap();
            assert!(shown == fresh, "{:?}", pair[1]);
        }
    }
}
