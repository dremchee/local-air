//! Time-based motion on the 720 px panel. Only running effects request frames.
use super::geometry::{Area, Point};
use crate::{app::segments::Segments, nav::Page};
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
/// Offset from the target and speed after `t` seconds on a critically damped
/// spring: the fastest return that does not oscillate.
fn damped(offset: f32, speed: f32, rate: f32, t: f32) -> (f32, f32) {
    let k = speed + rate * offset;
    let decay = (-rate * t).exp();
    ((offset + k * t) * decay, (speed - rate * k * t) * decay)
}

/// A selection moving between 0 and 1. A new target keeps the position and
/// the speed, so a reversal turns around smoothly and stays inside the track.
#[derive(Default, Clone, Copy)]
struct Spring {
    to: f32,
    offset: f32,
    speed: f32,
    start: Duration,
}
impl Spring {
    /// Half of the way takes 56 ms, the full way about 280 ms.
    const RATE: f32 = 30.;
    /// Less than a pixel on the widest track.
    const REST: f32 = 0.002;

    fn at(to: f32) -> Self {
        Self {
            to,
            ..Self::default()
        }
    }
    fn sample(self, now: Duration) -> (f32, f32) {
        let t = now.saturating_sub(self.start).as_secs_f32();
        damped(self.offset, self.speed, Self::RATE, t)
    }
    fn moving(self, now: Duration) -> bool {
        let (offset, speed) = self.sample(now);
        offset.abs() > Self::REST || speed.abs() > Self::REST * Self::RATE
    }
    fn position(self, now: Duration) -> f32 {
        self.to + self.sample(now).0
    }
    fn retarget(self, to: f32, now: Duration) -> Self {
        let (offset, speed) = self.sample(now);
        Self {
            to,
            offset: self.to + offset - to,
            speed,
            start: now,
        }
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
// Scroll coordinates stay inside the content. The renderer adds the elastic
// displacement so hit testing, row selection and caches use valid indices.
#[derive(Clone, Copy)]
enum Scroll {
    Glide {
        from: f32,
        speed: f32,
        start: Duration,
        stop: f32,
    },
    Spring {
        edge: f32,
        stretch: f32,
        speed: f32,
        start: Duration,
    },
}

const DRAG_TIME: f32 = 0.24;
const MIN_SPEED: f32 = 12.;
const SPRING_RATE: f32 = 19.;
const STRETCH: f32 = 64.;

#[derive(Default)]
pub struct Motion {
    pub now: Duration,
    key_flash: Option<(Point, Tween)>,
    caret_start: Duration,
    last: Option<(Duration, f32)>,
    speed: f32,
    coast: Option<Scroll>,
    stretch: f32,
    bar: Tween,
    slide: Option<Slide>,
    slide_light: bool,
    origin: Option<(f32, Duration)>,
    pub drag: Option<f32>,
    /// Moving switches by the middle of their row.
    knobs: Vec<(f32, Spring)>,
    segments: [Spring; 6],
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
    pub(crate) fn key_tapped(&mut self, pos: Point) {
        // A complete tap can arrive between two LCD frames. Track only
        // the position, so a change of case still lights the same key.
        self.key_flash = Some((pos, Tween::new(1., 0., self.now, 130)));
    }

    pub(crate) fn clear_key_flash(&mut self) {
        self.key_flash = None;
    }

    pub(crate) fn key_flash(&self, rect: Area) -> f32 {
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
        self.now = self.now.max(now);
        self.last = Some((now, value));
        self.speed = 0.;
        self.stretch = 0.;
        let stopped = self.coast.take().is_some();
        if stopped {
            self.hide_bar();
        }
        stopped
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
    pub(crate) fn visual(&self, scroll: f32) -> f32 {
        scroll + self.stretch
    }

    /// Wi-Fi uses its own displacement and return for pull-to-refresh.
    /// Keep sampling the same contact as it crosses back into the list.
    pub(crate) fn track_pull(&mut self, now: Duration, value: f32, released: bool) {
        self.now = self.now.max(now);
        self.stretch = 0.;
        self.velocity(now, value, released);
    }

    pub(crate) fn scroll_list(
        &mut self,
        now: Duration,
        raw: f32,
        limit: f32,
        released: bool,
        vertical: bool,
    ) -> f32 {
        self.now = self.now.max(now);
        let value = raw.clamp(0., limit);
        let excess = raw - value;
        self.stretch = if limit > 0. && !now.is_zero() {
            STRETCH * excess / (2. * STRETCH + excess.abs())
        } else {
            0.
        };
        // A reversal from the elastic region still moves displayed pixels,
        // even while its logical content position is pinned to the edge.
        let speed = self.velocity(now, self.visual(value), released);
        if vertical && self.bar.to == 0. && !released {
            self.bar = Tween::new(self.bar_opacity(), 1., now, 400);
        }
        if released {
            if self.stretch != 0. {
                self.coast = Some(Scroll::Spring {
                    edge: value,
                    stretch: self.stretch,
                    speed: 0.,
                    start: now,
                });
            } else if limit > 0. && speed.abs() > 100. {
                self.coast = Some(Scroll::Glide {
                    from: value,
                    speed,
                    start: now,
                    stop: DRAG_TIME * (speed.abs() / MIN_SPEED).ln(),
                });
            } else {
                self.hide_bar();
            }
        }
        value
    }

    pub fn coasting(&self) -> bool {
        self.coast.is_some()
    }

    pub fn coast(&mut self, limit: f32) -> Option<f32> {
        if limit <= 0. && self.coast.is_some() {
            self.finish_scroll();
            return Some(0.);
        }
        if let Some(Scroll::Glide {
            from,
            speed,
            start,
            stop,
        }) = self.coast
        {
            // Exponential drag. Solve the impact time so a late frame doesn't
            // make the bounce slower or stronger than it was on a fast panel.
            let elapsed = self.now.saturating_sub(start).as_secs_f32();
            let decay = (-elapsed.min(stop) / DRAG_TIME).exp();
            let x = from + speed * DRAG_TIME * (1. - decay);
            let edge = x.clamp(0., limit);
            if edge == x {
                if elapsed >= stop {
                    self.finish_scroll();
                }
                return Some(x);
            }
            if (x - edge) * speed < 0. {
                // A shrinking content range can put the viewport past an
                // edge while its velocity already points back into the list.
                self.finish_scroll();
                return Some(edge);
            }
            let remaining = (1. - (edge - from) / (speed * DRAG_TIME)).clamp(f32::EPSILON, 1.);
            let hit = Duration::from_secs_f32(-DRAG_TIME * remaining.ln());
            self.coast = Some(Scroll::Spring {
                edge,
                stretch: 0.,
                speed: speed * remaining * 0.65,
                start: start + hit,
            });
        }
        let Scroll::Spring {
            edge,
            stretch,
            speed,
            start,
        } = self.coast?
        else {
            return None;
        };
        // A report may replace the content during a glide. If the upper
        // edge has moved, there is no longer a spring at the original edge.
        if edge > 0. && edge != limit {
            self.finish_scroll();
            return Some(edge.min(limit));
        }
        let t = self.now.saturating_sub(start).as_secs_f32();
        // Critically damped return, without a second bounce.
        self.stretch = damped(stretch, speed, SPRING_RATE, t).0;
        if t >= 0.45 || (t > 0.06 && self.stretch.abs() < 0.4) {
            self.finish_scroll();
        }
        Some(edge.clamp(0., limit))
    }

    fn finish_scroll(&mut self) {
        self.coast = None;
        self.stretch = 0.;
        self.hide_bar();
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
        carousel: u8,
        wrap: bool,
        released: bool,
    ) -> Page {
        let current = f32::from(page.home_index());
        let first = if summary { -1. } else { 0. };
        // Package screens follow the quick panel.
        let last = 1. + f32::from(carousel);
        // A wrap-around swipe continues past either end: the first page
        // follows the last one at `last + 1`, and the last one precedes the
        // first one at `first - 1`.
        let (lo, hi) = if wrap {
            (first - 1., last + 1.)
        } else {
            (first, last)
        };
        let (origin, pressed) = self.origin.unwrap_or((current, self.now));
        // A re-grab during a wrapped slide starts from its own side.
        let current = match () {
            _ if wrap && origin > last && current == first => last + 1.,
            _ if wrap && origin < first && current == last => first - 1.,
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
            x.clamp(first - 1., last + 1.)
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
        let index = if to > last {
            first
        } else if to < first {
            last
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
        } else if index > 1. {
            Page::Carousel(index as u8 - 2)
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
        let now = self.now;
        let knob = self
            .knob(y)
            .unwrap_or_else(|| Spring::at(f32::from(!enabled)));
        self.knobs.retain(|(at, k)| *at != y && k.moving(now));
        self.knobs.push((y, knob.retarget(f32::from(enabled), now)));
    }
    fn knob(&self, y: f32) -> Option<Spring> {
        self.knobs
            .iter()
            .find(|(at, k)| *at == y && k.moving(self.now))
            .map(|(_, k)| *k)
    }
    pub fn switch(&self, y: f32, enabled: bool) -> f32 {
        self.knob(y)
            .map_or(f32::from(enabled), |k| k.position(self.now))
    }
    pub(crate) fn segment_position(&self, pair: Segments, right: bool) -> f32 {
        let slide = self.segments[pair as usize];
        if slide.moving(self.now) {
            slide.position(self.now)
        } else {
            f32::from(right)
        }
    }
    pub(crate) fn select_segment(&mut self, pair: Segments, right: bool) {
        let slide = &mut self.segments[pair as usize];
        if !slide.moving(self.now) {
            *slide = Spring::at(f32::from(!right));
        }
        *slide = slide.retarget(f32::from(right), self.now);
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
            || self.knobs.iter().any(|(_, k)| k.moving(self.now))
            || [self.light, self.bar, self.card, self.dot]
                .iter()
                .any(|k| k.moving(self.now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn gentle_flick_glides_then_a_touch_stops_it() {
        let mut m = Motion::default();
        m.down(MS(10), 0.);
        m.scroll_list(MS(110), 30., 500., true, true);
        m.now = MS(610);
        let x = m.coast(500.).unwrap();
        assert!((90. ..102.).contains(&x));
        assert!(m.down(MS(615), x));
        assert!(m.coast(500.).is_none());
    }

    #[test]
    fn both_edges_stretch_visually_then_return_without_changing_the_selection() {
        for (edge, sign) in [(0., -1.), (500., 1.)] {
            let mut m = Motion::default();
            m.down(MS(10), edge);
            assert_eq!(
                m.scroll_list(MS(110), edge + sign * 128., 500., true, false),
                edge
            );
            assert_eq!(m.visual(edge), edge + sign * 32.);
            m.now = MS(210);
            assert_eq!(m.coast(500.), Some(edge));
            assert!((0. ..32.).contains(&((m.visual(edge) - edge) * sign)));
            m.now = MS(610);
            assert_eq!(m.coast(500.), Some(edge));
            assert_eq!(m.visual(edge), edge);
            assert!(!m.coasting());
        }
    }

    #[test]
    fn impact_does_not_depend_on_the_render_rate() {
        let at = |step| {
            let mut m = Motion::default();
            m.down(MS(10), 300.);
            m.scroll_list(MS(110), 450., 500., true, true);
            for t in (110..=210).step_by(step) {
                m.now = MS(t);
                m.coast(500.);
            }
            m.visual(500.)
        };
        assert!(at(100) > 500.);
        assert_eq!(at(100), at(10));
    }

    #[test]
    fn stopping_distance_does_not_depend_on_the_render_rate() {
        let slide = |step| {
            let mut m = Motion::default();
            m.down(MS(10), 100.);
            let mut x = m.scroll_list(MS(60), 160., 900., true, false);
            for t in (60..=1560).step_by(step) {
                m.now = MS(t);
                if let Some(next) = m.coast(900.) {
                    x = next;
                }
            }
            assert!(!m.coasting());
            x
        };
        assert_eq!(slide(250), slide(10));
        assert!((440. ..450.).contains(&slide(10)));
    }

    #[test]
    fn grabbing_a_glide_fades_the_scrollbar_even_if_the_finger_turns() {
        let mut m = Motion::default();
        m.down(MS(10), 100.);
        m.scroll_list(MS(50), 140., 1000., false, true);
        m.scroll_list(MS(100), 200., 1000., true, true);
        m.now = MS(220);
        assert!(m.bar_opacity() > 0.);
        assert!(m.down(MS(220), 200.));
        m.now = MS(700);
        assert_eq!(m.bar_opacity(), 0.);
        assert!(!m.animating());
    }

    #[test]
    fn disappearance_of_the_list_ends_the_scroll() {
        let mut m = Motion::default();
        m.down(MS(10), 100.);
        m.scroll_list(MS(100), 200., 200., true, false);
        m.now = MS(110);
        assert_eq!(m.coast(0.), Some(0.));
        assert!(!m.coasting());
        assert_eq!(m.visual(0.), 0.);
    }

    #[test]
    fn reversing_an_elastic_drag_at_the_edge_glides_inward() {
        let mut m = Motion::default();
        m.down(MS(10), 400.);
        m.scroll_list(MS(60), 660., 500., false, false);
        m.scroll_list(MS(80), 500., 500., true, false);
        m.now = MS(110);
        let x = m.coast(500.).unwrap();
        assert!(x < 500.);
        assert_eq!(m.visual(x), x);
    }

    #[test]
    fn a_reversed_selection_keeps_its_speed_and_stays_on_the_track() {
        for reverse in (5..=250).step_by(5) {
            let mut m = Motion::default();
            m.switched(160., true);
            m.now = MS(reverse);
            let (before, speed) = m.knob(160.).unwrap().sample(m.now);
            m.switched(160., false);
            let (after, kept) = m.knob(160.).unwrap().sample(m.now);
            assert!((after - before - 1.).abs() < 1e-5);
            assert_eq!(kept, speed);
            // A third tap on the way back must not overshoot either.
            for t in reverse..=reverse + 700 {
                m.now = MS(t);
                if t == reverse + 40 {
                    m.switched(160., true);
                }
                let x = m.switch(160., t >= reverse + 40);
                assert!((-1e-5..=1.00001).contains(&x), "{x} at {t}");
            }
            assert_eq!(m.switch(160., true), 1.);
            assert!(!m.animating());
        }
    }

    #[test]
    fn switches_in_two_rows_move_independently() {
        let mut m = Motion::default();
        m.switched(160., true);
        m.now = MS(50);
        let first = m.switch(160., true);
        m.switched(260., false);
        assert_eq!(m.switch(160., true), first);
        assert_eq!(m.switch(260., false), 1.);
        m.now = MS(290);
        assert_eq!(m.switch(160., true), 1.);
        assert!((0. ..0.05).contains(&m.switch(260., false)));
        assert!(m.animating());
        m.now = MS(340);
        assert!(!m.animating());
        m.switched(360., true);
        assert_eq!(m.knobs.len(), 1);
    }
}
