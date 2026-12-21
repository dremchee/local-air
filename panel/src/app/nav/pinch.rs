use super::*;
use crate::{history::Layout, touch::Frame};

#[derive(Clone, Copy)]
pub(super) struct Pinch {
    center: f32,
    span: f32,
    cursor: usize,
}

impl Navigation {
    pub(crate) fn history_layout(&self) -> Layout {
        self.window
            .layout(self.history_width[self.window as usize].unwrap_or(self.window.width()))
    }

    pub fn touch_at(&mut self, frame: Frame, now: Duration) -> bool {
        if let Some([a, b]) = frame.pair {
            let center = pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            let span = (a - b).length().max(24.);
            if self.pinch.is_some() {
                return self.pinch_to(center.x, span, now);
            }
            if [a, b].iter().all(|p| Self::on_plot(*p)) && self.begin_pinch(center, span, now) {
                return true;
            }
        } else if self.end_pinch() {
            // The remaining finger has no Down, so lifting either finger
            // first cannot select a column or start a fling.
            return true;
        }
        frame.primary.is_some_and(|p| self.input_at(p, now))
    }

    pub(super) fn on_plot(p: Pos2) -> bool {
        (268.0..610.).contains(&p.y)
    }

    fn can_zoom(&self) -> bool {
        self.page == Page::History
            && self.power == Power::Closed
            && self.screen.mode == Mode::Active
            && !self.screen.fading()
    }

    pub fn begin_pinch(&mut self, center: Pos2, span: f32, now: Duration) -> bool {
        if !self.can_zoom()
            || !Self::on_plot(center)
            || self.contact.is_some_and(|c| !Self::on_plot(c.start))
            || !span.is_finite()
            || span <= 0.
            || !center.x.is_finite()
        {
            return false;
        }
        self.contact = None;
        self.motion.down(now, self.scroll);
        self.screen.touch(now);
        self.pinch = Some(Pinch {
            center: center.x,
            span,
            cursor: self.cursor,
        });
        true
    }

    pub fn pinch_to(&mut self, center: f32, span: f32, now: Duration) -> bool {
        let Some(last) = self.pinch else { return false };
        if !self.can_zoom() {
            return self.end_pinch();
        }
        if !center.is_finite() || !span.is_finite() || span <= 0. {
            return false;
        }
        self.screen.touch(now);
        self.motion.now = now;
        let old = self.history_layout();
        let layout = self.window.layout(old.width * (span / last.span));
        // Preserve the fractional slot under the midpoint, including two-finger pans.
        let margin = self.window.margin();
        let anchor = (last.center + self.scroll - margin) / old.width;
        let scroll = (margin + anchor * layout.width - center).clamp(0., layout.max_scroll());
        self.history_width[self.window as usize] = Some(layout.width);
        // Restore the original selection if the user reverses the pinch.
        self.cursor = last.cursor;
        self.move_list(scroll);
        self.pinch = Some(Pinch {
            center,
            span,
            ..last
        });
        true
    }

    pub fn end_pinch(&mut self) -> bool {
        self.pinch.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::touch::Touch;

    fn report(nav: &mut Navigation, touch: &mut Touch, events: &[(u16, i32)]) {
        for &(code, value) in events {
            assert!(touch.frame(3, code, value).is_none());
        }
        if let Some(frame) = touch.frame(0, 0, 0) {
            nav.touch_at(frame, Duration::from_millis(50));
        }
    }

    fn tap(nav: &mut Navigation, x: f32, y: f32) {
        nav.input(Pointer::Down(pos2(x, y)));
        nav.input(Pointer::Up(pos2(x, y)));
    }

    #[test]
    fn pinch_tracks_each_slot_and_either_release_without_tapping() {
        for first_up in [0, 1] {
            let mut n = Navigation::co2();
            n.open_history(Window::Month);
            n.scroll = n.history_layout().center(20, 0.) - 300.;
            n.focus_slot(20);
            let mut t = Touch::default();
            report(&mut n, &mut t, &[(57, 8), (53, 200), (54, 390)]);
            report(&mut n, &mut t, &[(47, 1), (57, 9), (53, 400), (54, 390)]);
            assert!(n.touching());
            assert_eq!(n.history_layout().width, Window::Month.width());
            // Only the second slot changes, then only the first one.
            report(&mut n, &mut t, &[(53, 500)]);
            assert_eq!(n.history_layout().center(20, n.scroll), 350.);
            report(&mut n, &mut t, &[(47, 0), (53, 100)]);
            assert_eq!(n.history_layout().width, 120.);
            assert_eq!(n.history_layout().center(20, n.scroll), 300.);
            let scroll = n.scroll;
            report(&mut n, &mut t, &[(47, first_up), (57, -1)]);
            report(&mut n, &mut t, &[(47, 1 - first_up), (53, 680)]);
            report(&mut n, &mut t, &[(57, -1)]);
            assert_eq!((n.cursor, n.scroll), (20, scroll));
            assert!(!n.touching() && !n.motion.coasting());
            tap(&mut n, 420., 400.);
            assert_eq!(n.cursor, 21);
            n.input(Pointer::Down(pos2(300., 400.)));
            n.input(Pointer::Move(pos2(380., 400.)));
            n.input(Pointer::Up(pos2(380., 400.)));
            assert_eq!(n.scroll, scroll - 80.);
        }
    }

    #[test]
    fn pinch_full_period_limits_tabs_and_help_keep_independent_scales() {
        let mut n = Navigation::co2();
        let now = Duration::from_secs(1);
        assert!(!n.begin_pinch(pos2(360., 410.), 100., now));
        n.open_history(Window::Day);
        assert!(!n.begin_pinch(pos2(360., 650.), 100., now));
        for w in [Window::Day, Window::Month] {
            assert_eq!(n.window, w);
            assert_eq!(n.history_layout().width, w.width());
            assert!(n.begin_pinch(pos2(360., 410.), 100., now));
            n.pinch_to(360., 1., now);
            let layout = n.history_layout();
            assert_eq!((layout.max_scroll(), n.scroll), (0., 0.));
            for i in 0..w.count() {
                let x = layout.center(i, n.scroll);
                assert!((40.0..680.).contains(&x));
                assert_eq!(layout.index(x, n.scroll), i);
            }
            n.end_pinch();
            tap(&mut n, layout.center(12, 0.), 410.);
            assert_eq!(n.cursor, 12);
            if w == Window::Day {
                tap(&mut n, 520., 650.);
            }
        }
        n.begin_pinch(pos2(360., 410.), 1., now);
        n.pinch_to(360., 100., now);
        n.end_pinch();
        assert_eq!(n.history_layout().width, 120.);
        let saved = (n.cursor, n.scroll);
        tap(&mut n, 140., 650.);
        assert_eq!((n.cursor, n.horizontal_limit()), (12, 0.));
        tap(&mut n, 660., 60.);
        assert_eq!(n.page, Page::Legend);
        tap(&mut n, 55., 55.);
        tap(&mut n, 520., 650.);
        assert_eq!((n.cursor, n.scroll), saved);
        assert_eq!(n.history_layout().width, 120.);
        n.open_history(Window::Month);
        assert_eq!(n.history_layout().width, Window::Month.width());
    }

    #[test]
    fn pinch_dropped_frame_releases_chart_and_does_not_produce_a_tap() {
        let mut n = Navigation::co2();
        n.open_history(Window::Day);
        let mut t = Touch::default();
        report(
            &mut n,
            &mut t,
            &[
                (57, 1),
                (53, 200),
                (54, 400),
                (47, 1),
                (57, 2),
                (53, 500),
                (54, 400),
            ],
        );
        assert!(n.touching());
        n.touch_at(t.frame(0, 3, 0).unwrap(), Duration::from_millis(90));
        assert!(!n.touching());
        report(&mut n, &mut t, &[(53, 210)]);
        assert_eq!(n.cursor, 95);
    }
}
