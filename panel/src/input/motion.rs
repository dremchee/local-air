//! Time-based motion on the 720 px panel. Only running effects request frames.
use crate::{nav::Page, ui::segments::Segments};
use std::time::Duration;

#[derive(Default, Clone, Copy)]
pub(crate) struct Tween {
    from: f32,
    to: f32,
    start: Duration,
    ms: u32,
}
impl Tween {
    pub(crate) fn new(from: f32, to: f32, start: Duration, ms: u32) -> Self {
        Self {
            from,
            to,
            start,
            ms,
        }
    }
    fn t(self, now: Duration) -> f32 {
        if self.ms == 0 {
            1.
        } else {
            (now.saturating_sub(self.start).as_secs_f32() * 1000. / self.ms as f32).min(1.)
        }
    }
    fn sample(self, t: f32) -> f32 {
        self.from + (self.to - self.from) * t
    }
    pub(crate) fn moving(self, now: Duration) -> bool {
        self.t(now) < 1.
    }
    pub(crate) fn quad(self, now: Duration) -> f32 {
        let t = self.t(now);
        self.sample(if t < 0.5 {
            2. * t * t
        } else {
            1. - 2. * (1. - t).powi(2)
        })
    }
}
// A single, speed-dependent overshoot. Both segments meet at zero velocity
// at the peak. Keep the final destination and the page indicator discrete.
struct Slide {
    from: f32,
    to: f32,
    travel: Tween,
    slope: f32,
    settle: Option<Tween>,
}
impl Slide {
    fn new(from: f32, to: f32, speed: f32, now: Duration, commit: bool) -> Self {
        let distance = to - from;
        let overshoot = if commit && speed * distance > 0. {
            ((speed.abs() - 540.) / 200.).clamp(0., 8.) * distance.signum() / 720.
        } else {
            0.
        };
        let peak = to + overshoot;
        let ms = (235. * distance.abs().sqrt()) as u32 + 65;
        let travel_ms = if overshoot != 0. { ms * 71 / 100 } else { ms };
        let travel = Tween::new(from, peak, now, travel_ms);
        let slope = (speed * travel_ms as f32 / (720_000. * (peak - from))).clamp(0., 3.);
        let settle = (overshoot != 0.)
            .then(|| Tween::new(peak, to, now + Duration::from_millis(travel_ms.into()), 88));
        Self {
            from,
            to,
            travel,
            slope,
            settle,
        }
    }
    fn moving(&self, now: Duration) -> bool {
        self.settle.unwrap_or(self.travel).moving(now)
    }
    fn position(&self, now: Duration) -> f32 {
        if let Some(s) = self.settle.filter(|s| now >= s.start) {
            let t = s.t(now);
            return s.sample(t * t * (3. - 2. * t));
        }
        let t = self.travel.t(now);
        // CSS ease (0.25, 0.1, 0.25, 1). Invert its time coordinate.
        // On a flick, raise the first control point to carry release speed.
        let mut u = t;
        for _ in 0..5 {
            let error = u * (0.75 + u * (u - 0.75)) - t;
            u = (u - error / (0.75 + u * (3. * u - 1.5))).clamp(0., 1.);
        }
        let y1 = (self.slope * 0.25).max(0.1);
        let u = u * u * (3. - 2. * u) + 3. * y1 * u * (1. - u).powi(2);
        self.travel.sample(u.clamp(0., 1.))
    }
}
#[derive(Default)]
pub struct Motion {
    pub now: Duration,
    key_flash: Option<(egui::Pos2, Tween)>,
    caret_start: Duration,
    last: Option<(Duration, f32)>,
    speed: f32,
    coast: Option<Tween>,
    bar: Tween,
    slide: Option<Slide>,
    slide_light: bool,
    origin: Option<(f32, Duration)>,
    pub drag: Option<f32>,
    switch_y: f32,
    knob: Tween,
    segments: [Tween; 6],
    light: Tween,
    pub card_step: i32,
    card: Tween,
    dot: Tween,
    // A page replaced by another slides out. Back slides the other way.
    transition: Tween,
    transition_back: bool,
    /// The slide is vertical: a keyboard rises (true) or falls (false).
    transition_rise: Option<bool>,
}

/// Length of the slide between two pages.
pub const TRANSITION_MS: u32 = 220;

impl Motion {
    pub(crate) fn key_tapped(&mut self, pos: egui::Pos2) {
        // A complete tap can arrive between two LCD frames. Track only
        // the position, so a change of case still lights the same key.
        self.key_flash = Some((pos, Tween::new(1., 0., self.now, 130)));
    }

    pub(crate) fn clear_key_flash(&mut self) {
        self.key_flash = None;
    }

    pub(crate) fn key_flash(&self, rect: egui::Rect) -> f32 {
        self.key_flash
            .filter(|(pos, _)| rect.contains(*pos))
            .map_or(0., |(_, fade)| fade.quad(self.now))
    }

    pub(crate) fn restart_caret(&mut self) {
        self.caret_start = self.now;
    }

    pub(crate) fn caret_visible(&self) -> bool {
        self.now.saturating_sub(self.caret_start).as_millis() % 1000 < 500
    }

    pub(crate) fn next_blink(&self) -> Duration {
        let elapsed = self.now.saturating_sub(self.caret_start).as_millis() as u64;
        self.caret_start + Duration::from_millis((elapsed / 500 + 1) * 500)
    }

    pub fn down(&mut self, now: Duration, value: f32) -> bool {
        self.last = Some((now, value));
        self.speed = 0.;
        self.coast.take().is_some()
    }
    pub fn cancel(&mut self) {
        *self = Self {
            now: self.now,
            ..Default::default()
        };
    }
    // Sample actual input in pixels, independently of paint frequency. A hold
    // before lift-off should bleed off momentum even without new move events.
    pub(crate) fn velocity(&mut self, now: Duration, value: f32, released: bool) -> f32 {
        if let Some((at, prev)) = self.last {
            let dt = now.saturating_sub(at).as_secs_f32();
            if dt > 0. && (value - prev).abs() >= 2. {
                let v = ((value - prev) / dt.max(0.006)).clamp(-3600., 3600.);
                // Smooth jitter within a stroke, but respond immediately to reversal.
                self.speed = if v * self.speed > 0. && dt < 0.1 {
                    self.speed + (v - self.speed) * (dt / (dt + 0.016))
                } else {
                    v
                };
                self.last = Some((now, value));
            } else if released {
                self.speed *= ((0.1 - dt) / 0.07).clamp(0., 1.);
            }
        }
        if released {
            self.last = None;
        }
        self.speed
    }
    pub fn flick(&mut self, now: Duration, value: f32, released: bool, vertical: bool) {
        let speed = self.velocity(now, value, released);
        if vertical && self.bar.to == 0. && !released {
            self.bar = Tween::new(self.bar_opacity(), 1., now, 400);
        }
        if released {
            if speed.abs() > 140. {
                // Constant deceleration. Integrate from release, not by frame count.
                let seconds = speed.abs() / 3600.;
                self.coast = Some(Tween::new(
                    value,
                    value + 0.5 * speed * seconds,
                    now,
                    (seconds * 1000.) as u32,
                ));
            } else {
                self.hide_bar();
            }
        }
    }
    pub fn coasting(&self) -> bool {
        self.coast.is_some()
    }
    pub fn coast(&mut self, limit: f32) -> Option<f32> {
        let k = self.coast?;
        let t = k.t(self.now);
        let x = k.sample(t * (2. - t));
        if x <= 0. || x >= limit || t >= 1. {
            self.coast = None;
            self.hide_bar();
        }
        Some(x.clamp(0., limit))
    }
    pub fn hide_bar(&mut self) {
        if self.bar.to > 0. {
            self.bar = Tween::new(self.bar_opacity(), 0., self.now, 400);
        }
    }
    pub fn bar_opacity(&self) -> f32 {
        self.bar.sample(self.bar.t(self.now))
    }
    // Keep the expanded controls on the moving page until it has left the
    // display. A re-grab must not replace them with the three shortcuts.
    pub fn sliding_light(&self) -> bool {
        self.slide_light
            && (self.drag.is_some() || self.slide.as_ref().is_some_and(|s| s.moving(self.now)))
    }
    pub fn grab_page(&mut self, page: Page) -> bool {
        self.slide_light = page == Page::Light || self.sliding_light();
        let x = self.position(page.home_index());
        let moving = self.slide.take().is_some_and(|s| s.moving(self.now));
        self.origin = Some((x, self.now));
        self.drag = moving.then_some(x);
        self.down(self.now, x * 720.);
        moving
    }
    pub fn swipe(
        &mut self,
        dx: f32,
        page: Page,
        summary: bool,
        wrap: bool,
        released: bool,
    ) -> Page {
        let current = f32::from(page.home_index());
        let first = if summary { -1. } else { 0. };
        // A wrap-around swipe continues past either end: the first page
        // follows the last one at index 2, and the last one precedes the
        // first one at `first - 1`.
        let (lo, hi) = if wrap { (first - 1., 2.) } else { (first, 1.) };
        let (origin, pressed) = self.origin.unwrap_or((current, self.now));
        // A re-grab during a wrapped slide starts from its own side.
        let current = match () {
            _ if wrap && origin > 1. && current == first => 2.,
            _ if wrap && origin < first && current == 1. => first - 1.,
            _ => current,
        };
        // Swiper Slide resistance, in panel pixels. A re-grab starts at the
        // displayed offset, even when the previous slide is beyond an edge.
        let raw = origin - dx / 720.;
        let edge = raw.clamp(origin.min(lo), origin.max(hi));
        let extra = (raw - edge) * 720.;
        let x = if extra == 0. {
            raw
        } else {
            edge + extra.signum() * (extra.abs().powf(0.85) - 1.).max(0.) / 720.
        };
        let x = if wrap {
            x.clamp(lo, hi)
        } else {
            x.clamp(first - 1., 2.)
        };
        if summary && (x < 0. || x > 1.) {
            // Settle in-card effects before rasterizing the two visible pages.
            self.card = Tween::default();
            self.light = Tween::default();
        }
        let speed = self.velocity(self.now, x * 720., released);
        if !released {
            self.drag = Some(x);
            return page;
        }
        // Duration selects the page. Release speed only shapes the animation.
        let to = if x <= lo || x >= hi {
            x.clamp(lo, hi)
        } else if dx.abs() < 12. {
            current
        } else if self.now.saturating_sub(pressed) <= Duration::from_millis(300) {
            // Direction chooses the adjacent page in the interval currently
            // under the finger, including a re-grab during the previous slide.
            if dx < 0. {
                x.ceil()
            } else {
                x.floor()
            }
        } else {
            (x + 0.5).floor()
        };
        let expanded = page == Page::Light || self.sliding_light();
        self.slide = (x != to).then(|| {
            Slide::new(
                x,
                to,
                speed,
                self.now,
                to != current && (lo..hi).contains(&x),
            )
        });
        self.origin = None;
        self.drag = None;
        let index = if to > 1. {
            first
        } else if to < first {
            1.
        } else {
            to
        };
        let shown = f32::from(page.home_index());
        if index != shown {
            self.dot = Tween::new(self.dot(shown), index, self.now, 150);
        }
        if index < 0. {
            Page::Summary
        } else if index == 0. {
            Page::Sensors
        } else if expanded {
            Page::Light
        } else {
            Page::Quick
        }
    }
    /// Where the running slide of the home pages started and ends.
    pub fn slide_ends(&self) -> Option<(f32, f32)> {
        self.slide
            .as_ref()
            .filter(|s| s.moving(self.now))
            .map(|s| (s.from, s.to))
    }
    pub fn position(&self, page: impl Into<f32>) -> f32 {
        self.drag
            .or_else(|| {
                self.slide
                    .as_ref()
                    .filter(|s| s.moving(self.now))
                    .map(|s| s.position(self.now))
            })
            .unwrap_or_else(|| page.into())
    }
    pub fn dot(&self, page: impl Into<f32>) -> f32 {
        if self.dot.moving(self.now) {
            self.dot.sample(self.dot.t(self.now))
        } else {
            page.into()
        }
    }
    pub fn switched(&mut self, y: f32, enabled: bool) {
        let from = self.switch(y, !enabled);
        self.knob = Tween::new(from, f32::from(enabled), self.now, 200);
        self.switch_y = y;
    }
    pub fn switch(&self, y: f32, enabled: bool) -> f32 {
        if y == self.switch_y && self.knob.moving(self.now) {
            self.knob.quad(self.now)
        } else {
            f32::from(enabled)
        }
    }
    pub(crate) fn segment_position(&self, pair: Segments, right: bool) -> f32 {
        let slide = self.segments[pair as usize];
        if slide.moving(self.now) {
            slide.quad(self.now)
        } else {
            f32::from(right)
        }
    }
    pub(crate) fn select_segment(&mut self, pair: Segments, right: bool) {
        let from = self.segment_position(pair, !right);
        let to = f32::from(right);
        let ms = (180. * (to - from).abs().sqrt()).round() as u32;
        self.segments[pair as usize] = Tween::new(from, to, self.now, ms);
    }
    /// Full-screen dialogs can overlay a page without changing its identity.
    pub(crate) fn start_transition(&mut self, back: bool) {
        self.transition = Tween::new(0., 1., self.now, TRANSITION_MS);
        self.transition_back = back;
        self.transition_rise = None;
    }

    pub fn page(&mut self, old: Page, new: Page, back: bool) {
        if let (Page::OffTimer(_), Page::OffTimer(adapter)) = (old, new) {
            self.select_segment(Segments::Power, !adapter);
            return;
        }
        // Swipes between home pages and the light panel have their own motion.
        let light = matches!(old, Page::Light) || matches!(new, Page::Light);
        if !light && !(old.is_home() && new.is_home()) {
            self.cancel();
            // The offset editor raises its keypad itself.
            if matches!((old, new), (Page::Offset(_), Page::Offset(_)))
                && (old.keyboard() || new.keyboard())
            {
                return;
            }
            self.start_transition(back);
            self.transition_rise = (old.keyboard() != new.keyboard()).then_some(new.keyboard());
            return;
        }
        let opening = new == Page::Light;
        let quick = matches!(
            (old, new),
            (Page::Quick, Page::Light) | (Page::Light, Page::Quick)
        );
        let current = self.light(!opening).0;
        let now = self.now;
        self.cancel();
        if quick {
            self.light = Tween::new(current, f32::from(opening), now, 500);
        }
    }
    pub fn light(&self, open: bool) -> (f32, f32) {
        let k = self.light;
        if !k.moving(self.now) {
            return (f32::from(open), f32::from(open));
        }
        let t = k.t(self.now) - 1.;
        (
            k.sample(1. + 2.70158 * t * t * t + 1.70158 * t * t),
            k.sample(t + 1.).clamp(0., 1.),
        )
    }
    pub fn select(&mut self, offset: usize) {
        self.card_step = if offset > 2 {
            offset as i32 - 5
        } else {
            offset as i32
        };
        self.card = Tween::new(0., 1., self.now, 240);
    }
    pub fn card(&self) -> f32 {
        self.card.t(self.now)
    }
    /// The eased slide progress, its start and whether it goes back.
    /// Whether the running slide is a keyboard rising or falling.
    pub fn transition_rise(&self) -> Option<bool> {
        self.transition().and(self.transition_rise)
    }
    pub fn transition(&self) -> Option<(f32, Duration, bool)> {
        let k = self.transition;
        k.moving(self.now).then(|| {
            let t = 1. - k.t(self.now);
            (1. - t * t * t, k.start, self.transition_back)
        })
    }
    /// Starts the slide later, so time spent drawing its first frame does
    /// not skip the first steps.
    pub(crate) fn delay_transition(&mut self, by: Duration) {
        self.transition.start += by;
    }
    pub fn animating(&self) -> bool {
        self.transition.moving(self.now)
            || self
                .key_flash
                .is_some_and(|(_, fade)| fade.moving(self.now))
            || self.coast.is_some()
            || self.segments.iter().any(|k| k.moving(self.now))
            || self.slide.as_ref().is_some_and(|s| s.moving(self.now))
            || [self.knob, self.light, self.bar, self.card, self.dot]
                .iter()
                .any(|k| k.moving(self.now))
    }
}
