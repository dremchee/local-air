//! CGS1 Screen::SaverType. Clock and readings share the foreground snapshot.
use super::*;
use crate::locale::Key;
use std::{f32::consts::TAU, time::Duration};

mod eyes;
mod flip;
mod gpu;
use flip::{Card, Flap};

// The stock hands are transparent 720 x 720 sprites. Keep a one-pixel
// transparent rim for filtering and rotate just the nonempty strip.
pub(super) struct Hand {
    texture: TextureHandle,
    rect: Rect,
}
impl Hand {
    pub(super) fn new(ctx: &Context, key: &str, bytes: &[u8]) -> Result<Self> {
        let (size, rgba) = rgba(bytes)?;
        if size != [SIDE, SIDE] {
            return Err("unexpected clock face size".into());
        }
        let (mut l, mut r, mut t, mut b) = (SIDE, 0, SIDE, 0);
        for (i, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] > 0 {
                l = l.min(i % SIDE);
                r = r.max(i % SIDE);
                t = t.min(i / SIDE);
                b = b.max(i / SIDE);
            }
        }
        if l == SIDE {
            return Err("empty clock hand".into());
        }
        let x = l.saturating_sub(1)..(r + 2).min(SIDE);
        let y = t.saturating_sub(1)..(b + 2).min(SIDE);
        let mut strip = Vec::with_capacity(x.len() * y.len() * 4);
        for row in y.clone() {
            strip.extend_from_slice(&rgba[(row * SIDE + x.start) * 4..(row * SIDE + x.end) * 4]);
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([x.len(), y.len()], &strip);
        let rect = Rect::from_min_max(
            pos2(x.start as f32, y.start as f32),
            pos2(x.end as f32, y.end as f32),
        );
        Ok(Self {
            texture: ctx.load_texture(key, img, egui::TextureOptions::LINEAR),
            rect,
        })
    }
    fn paint(&self, p: &Painter, turns: f32) {
        let mut mesh = egui::Mesh::with_texture(self.texture.id());
        mesh.add_rect_with_uv(
            self.rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            WHITE,
        );
        mesh.rotate(egui::emath::Rot2::from_angle(turns * TAU), pos2(360., 360.));
        p.add(mesh);
    }
}

#[derive(Default)]
pub(super) struct SaverMotion {
    kind: Option<u8>,
    date: Option<time::Date>,
    colors: [Tint; 5],
    hands: Hands,
    flaps: [Flap; 3],
    direct: gpu::Clock,
    eyes: eyes::Face,
}

#[derive(Default)]
struct Tint {
    current: Color32,
    start: Option<(Duration, Color32)>,
    target: Color32,
}
impl Tint {
    fn update(&mut self, now: Duration, target: Color32, initial: bool) {
        if initial {
            self.current = target;
            self.target = target;
            self.start = None;
            return;
        }
        if let Some((at, from)) = self.start {
            let t = now.saturating_sub(at).as_secs_f32().min(1.);
            self.current = from.lerp_to_gamma(self.target, t);
            if t >= 1. {
                self.start = None;
            }
        }
        if target != self.target {
            self.start = Some((now, self.current));
            self.target = target;
        }
    }
}

#[derive(Default)]
struct Hands {
    turns: [f32; 3],
    seconds: u32,
    start: Option<(Duration, [f32; 3])>,
}
fn clock_turns(seconds: u32) -> [f32; 3] {
    let minutes = seconds / 60;
    [
        (minutes % 720) as f32 / 720.,
        (minutes % 60) as f32 / 60.,
        (seconds % 60) as f32 / 60.,
    ]
}
impl Hands {
    fn update(&mut self, now: Duration, seconds: u32, initial: bool) {
        if initial {
            self.turns = clock_turns(seconds);
            self.seconds = seconds;
            self.start = None;
            return;
        }
        // QClock: a 100ms clockwise InExpo tick, including the wrap at :59.
        if let Some((at, from)) = self.start {
            let t = (now.saturating_sub(at).as_secs_f32() * 10.).min(1.);
            let to = clock_turns(self.seconds);
            if t >= 1. {
                self.turns = to;
                self.start = None;
            } else {
                let k = if t == 0. {
                    0.
                } else {
                    2f32.powf(10. * (t - 1.))
                };
                self.turns = std::array::from_fn(|i| {
                    (from[i] + (to[i] - from[i]).rem_euclid(1.) * k).fract()
                });
            }
        }
        if self.seconds != seconds {
            self.seconds = seconds;
            self.start = Some((now, self.turns));
        }
    }
}

fn flip_values(seconds: u32, h24: bool) -> [u16; 2] {
    let h = ((seconds / 3600) % 24) as u16;
    [
        if h24 { h } else { (h + 11) % 12 + 1 },
        ((seconds / 60) % 60) as u16,
    ]
}

const WHITE: Color32 = Color32::WHITE;
const LABELS: [Key; 5] = [
    Key::Pm25,
    Key::Tvoc,
    Key::Co,
    Key::HumidityShort,
    Key::TemperatureShort,
];

fn direction(turns: f32) -> egui::Vec2 {
    let (sin, cos) = (turns * TAU).sin_cos();
    vec2(sin, -cos)
}

fn text(p: &Painter, center: Pos2, s: &str, size: f32, color: Color32) {
    p.text(
        center,
        Align2::CENTER_CENTER,
        s,
        FontId::proportional(size),
        color,
    );
}

fn sensor_label(locale: locale::Locale, p: &Painter, center: Pos2, i: usize) {
    // The device's Roboto subset has no U+2082.
    if i == 2 {
        text(
            p,
            center - vec2(5., 0.),
            locale.text(LABELS[i]),
            24.,
            color::variant::MUTED_SAVER,
        );
        text(
            p,
            center + vec2(17., 6.),
            "2",
            15.,
            color::variant::MUTED_SAVER,
        );
    } else {
        text(
            p,
            center,
            locale.text(LABELS[i]),
            24.,
            color::variant::MUTED_SAVER,
        );
    }
}

fn ticks(p: &Painter, center: Pos2, top: Color32, bottom: Option<Color32>) {
    for tick in 0..48 {
        if bottom.is_some() && matches!(tick, 12 | 36) {
            continue;
        }
        let d = direction(tick as f32 / 48.);
        let color = if d.y > 0. { bottom.unwrap_or(top) } else { top };
        let inner = if tick % 6 == 0 { 62. } else { 66. };
        p.line_segment([center + d * inner, center + d * 75.], (2., color));
    }
}

// The clock and calendar change independently of the weather and sensor strip.
#[derive(PartialEq, Eq)]
pub(super) struct FlipFace {
    outside: Option<forecast::Outside>,
    locale: locale::Locale,
    readings: Option<[String; 5]>,
    colors: [Color32; 5],
}

impl FlipFace {
    pub(super) fn same_header(&self, other: &Self) -> bool {
        self.outside == other.outside && self.readings.is_some() == other.readings.is_some()
    }
}

impl Egui {
    pub(super) fn flip_face(&self, app: &App) -> FlipFace {
        let prefs = &app.screen.prefs;
        FlipFace {
            outside: self.outside(app),
            locale: prefs.locale,
            readings: (prefs.saver == 2)
                .then(|| std::array::from_fn(|i| self.saver_reading(app, i).to_owned())),
            colors: std::array::from_fn(|i| self.light_color(i)),
        }
    }

    fn saver_seconds(&self, app: &App) -> u32 {
        // Replays can render without device controls. Leave the previous
        // tick intact so Screen::tick can still detect minute boundaries.
        if app.station.simulated {
            self.display_time(app).map_or(0, |d| {
                u32::from(d.hour()) * 3600 + u32::from(d.minute()) * 60 + u32::from(d.second())
            })
        } else {
            app.screen.seconds
        }
    }

    fn sensor_color(&self, app: &App, i: usize) -> Color32 {
        app.adjusted_value(i)
            .map(|v| quality::grade(KEYS[i], v, app.screen.prefs.units.china).0)
            .unwrap_or(color::READING_INACTIVE)
    }

    /// Only determines whether a sensor update requires its own frame.
    /// Input, clock changes, transitions, power and animations still schedule frames.
    pub fn sample_needs_frame(&self, app: &App) -> bool {
        let screen = &app.screen;
        match screen.mode {
            screen::Mode::Off => false,
            screen::Mode::Saver if screen.prefs.saver_kind() == 1 => {
                self.saver_motion.kind != Some(1)
                    || self.saver_motion.date != self.display_time(app).map(|d| d.date())
                    || self
                        .saver_motion
                        .colors
                        .iter()
                        .enumerate()
                        .any(|(i, tint)| tint.target != self.sensor_color(app, i))
            }
            _ => true,
        }
    }

    pub(super) fn update_saver_motion(&mut self, app: &App) {
        let screen = &app.screen;
        if screen.mode != screen::Mode::Saver || app.addon_saver_active() {
            if self.saver_motion.kind.is_some() {
                self.saver_motion = SaverMotion::default();
            }
            return;
        }
        let kind = screen.prefs.saver_kind();
        let now = app.navigation.motion.now;
        let initial = self.saver_motion.kind != Some(kind);
        if initial {
            self.saver_motion = SaverMotion {
                kind: Some(kind),
                ..Default::default()
            };
        }
        if kind == screen::EYES {
            let readings = std::array::from_fn(|i| app.adjusted_value(i));
            self.saver_motion
                .eyes
                .update(now, readings, screen.prefs.units.china);
            return;
        }
        let date = self.display_time(app).map(|d| d.date());
        let clock_appeared = date.is_some() && self.saver_motion.date.is_none();
        self.saver_motion.date = date;
        for i in 0..KEYS.len() {
            let color = self.sensor_color(app, i);
            self.saver_motion.colors[i].update(now, color, initial);
        }
        if screen.clock_unavailable {
            self.saver_motion.hands = Hands::default();
            self.saver_motion.flaps = Default::default();
            self.saver_motion.direct.reset();
        } else if kind == 0 {
            self.saver_motion
                .hands
                .update(now, self.saver_seconds(app), initial || clock_appeared);
        }
    }

    pub fn saver_animating(&self, app: &App) -> bool {
        if app.screen.fading() {
            return true;
        }
        let state = &self.saver_motion;
        if state.kind == Some(screen::EYES) {
            return app.screen.mode == screen::Mode::Saver && app.screen.prefs.eyes;
        }
        if state.direct.moving() {
            return true;
        }
        state.hands.start.is_some()
            || state.flaps.iter().any(Flap::moving)
            || state.colors.iter().any(|c| c.start.is_some())
    }

    pub(super) fn compose_saver_motion(&mut self, app: &App, pixels: &mut [Pixel]) {
        self.saver_motion.direct.reset();
        if app.screen.clock_unavailable || !matches!(self.saver_motion.kind, Some(1 | 2)) {
            return;
        }
        let now = app.navigation.motion.now;
        let screen = &app.screen;
        let [hour, minute] = flip_values(self.saver_seconds(app), screen.prefs.clock.h24);
        self.saver_motion.flaps[0].draw(now, hour, Card::HOUR, pixels);
        self.saver_motion.flaps[1].draw(now, minute, Card::MINUTE, pixels);
        if let Some(date) = self.display_time(app) {
            let key =
                u16::from(date.weekday().number_days_from_monday()) * 32 + u16::from(date.day());
            self.saver_motion.flaps[2].draw(now, key, Card::DATE, pixels);
        }
    }

    pub(super) fn saver(&self, app: &App, p: &Painter, kind: u8) {
        let analog = !matches!(kind, 1 | 2);
        if analog {
            self.analog_clock(app, p);
        }
        if app.screen.clock_unavailable {
            let size = if analog { 32. } else { 96. };
            text(p, pos2(360., 360.), crate::datetime::NO_CLOCK, size, WHITE);
        }
        if let Some(date) = self.display_time(app) {
            let day = app
                .screen
                .prefs
                .locale
                .weekday(date.weekday().number_days_from_monday() as usize);
            let number = date.day().to_string();
            if analog {
                self.image(p, "date_background", 575., 575.);
                text(p, pos2(635., 608.), day, 24., color::variant::MUTED_SAVER);
                text(p, pos2(635., 660.), &number, 30., WHITE);
            } else {
                text(p, pos2(618., 68.), day, 30., WHITE);
                p.text(
                    pos2(618., 136.),
                    Align2::CENTER_CENTER,
                    number,
                    FontId::new(48., din()),
                    WHITE,
                );
            }
        }
    }

    fn light_color(&self, i: usize) -> Color32 {
        self.saver_motion.colors[i].current
    }

    fn saver_reading<'a>(&self, app: &'a App, i: usize) -> &'a str {
        let value = &app.station.values[i];
        if value.value.is_some() {
            &value.display
        } else if i == 1 && matches!(value.state.as_str(), "initializing" | "preparing") {
            app.screen.prefs.locale.text(Key::WarmingUp)
        } else {
            "--"
        }
    }

    fn analog_clock(&self, app: &App, p: &Painter) {
        if let Some(weather) = self.outside(app) {
            weather.draw_sky(p, pos2(85., 85.), 88.);
            let font = crate::ui::widgets::fit_font(p, &weather.temp, 48., 120.);
            p.text(
                pos2(635., 85.),
                Align2::CENTER_CENTER,
                &weather.temp,
                font,
                WHITE,
            );
            let center = pos2(85., 635.);
            for tick in 0..24 {
                let d = direction(tick as f32 / 24.);
                let inner = if tick % 3 == 0 { 49. } else { 52. };
                p.line_segment([center + d * inner, center + d * 60.], (2., weather.color));
            }
            text(
                p,
                center - vec2(0., 15.),
                "AQI",
                24.,
                color::variant::MUTED_SAVER,
            );
            text(
                p,
                center + vec2(0., 15.),
                &weather.aqi.map_or_else(|| "--".into(), |v| v.to_string()),
                30.,
                WHITE,
            );
        }
        for (i, center) in [
            (0, pos2(360., 215.)),
            (1, pos2(215., 360.)),
            (2, pos2(505., 360.)),
        ] {
            ticks(p, center, self.light_color(i), None);
            sensor_label(app.screen.prefs.locale, p, center - vec2(0., 17.), i);
            let value = self.saver_reading(app, i);
            let size = if value.len() > 5 || value.chars().any(char::is_alphabetic) {
                22.
            } else {
                30.
            };
            text(p, center + vec2(0., 16.), value, size, WHITE);
        }
        let climate = pos2(360., 505.);
        ticks(p, climate, self.light_color(4), Some(self.light_color(3)));
        p.line_segment(
            [pos2(285., 505.), pos2(435., 505.)],
            (2., color::variant::MUTED_SAVER),
        );
        text(
            p,
            pos2(360., 482.),
            &format!("{}°", self.saver_reading(app, 4)),
            30.,
            WHITE,
        );
        text(
            p,
            pos2(360., 528.),
            &format!("{}%", self.saver_reading(app, 3)),
            30.,
            WHITE,
        );

        if !app.screen.clock_unavailable {
            for (hand, turns) in self.hands.iter().zip(self.saver_motion.hands.turns) {
                hand.paint(p, turns);
            }
        }
    }

    pub(super) fn flip_background(&self, p: &Painter, face: &FlipFace) {
        for x in [30., 545.] {
            p.rect_filled(
                Rect::from_min_size(pos2(x, 30.), vec2(145., 145.)),
                24.,
                Color32::BLACK,
            );
            for (name, y, h) in [
                ("small_background_content", 34., 137.),
                ("small_axis", 93., 19.),
            ] {
                p.image(
                    self.icons[name].id(),
                    Rect::from_min_size(pos2(x + 4., y), vec2(137., h)),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    WHITE,
                );
            }
        }
        for x in [190., 530.] {
            p.rect_filled(
                Rect::from_center_size(pos2(x, 360.), vec2(320., 310.)),
                24.,
                Color32::BLACK,
            );
            let texture = &self.icons["background_content"];
            p.image(
                texture.id(),
                Rect::from_center_size(pos2(x, 360.), vec2(312., 302.)),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
        }
        self.flip_weather(p, face);
    }
    pub(super) fn flip_digits(&self, app: &App, frame: &mut [Pixel]) {
        let screen = &app.screen;
        if screen.clock_unavailable {
            return;
        }
        let [hour, minute] = flip_values(self.saver_seconds(app), screen.prefs.clock.h24);
        for (x, n) in [(190, hour), (530, minute)] {
            self.digits[(n / 10) as usize].draw(frame, x - 104, 265);
            self.digits[(n % 10) as usize].draw(frame, x + 10, 265);
            self.axis.draw(frame, x - 157, 339);
        }
    }
    fn led(&self, p: &Painter, x: f32, y: f32, color: Color32, bar: bool) {
        // Recreate the halos and 2 px dark bezels without a GPU blur pass.
        let center = pos2(x, y);
        if bar {
            for (extra, alpha) in [(12., 0.035), (8., 0.065), (4., 0.12), (2., 0.18)] {
                p.rect_filled(
                    Rect::from_center_size(center, vec2(68. + extra, 10. + extra)),
                    (10. + extra) / 2.,
                    color.gamma_multiply(alpha),
                );
            }
            p.rect_filled(
                Rect::from_center_size(center, vec2(68., 10.)),
                5.,
                color::variant::SAVER_MARK,
            );
            p.rect_filled(Rect::from_center_size(center, vec2(64., 6.)), 3., color);
        } else {
            for (r, alpha) in [
                (42., 0.014),
                (39., 0.022),
                (36., 0.035),
                (33., 0.046),
                (30., 0.063),
                (27., 0.08),
            ] {
                p.circle_filled(center, r, color.gamma_multiply(alpha));
            }
            p.circle_filled(center, 25., color::variant::SAVER_MARK);
            p.circle_filled(center, 23., color);
            self.image(p, "lattice", x - 25., y - 25.);
        }
    }
    fn flip_weather(&self, p: &Painter, face: &FlipFace) {
        let readings = face.readings.is_some();
        let outside = &face.outside;
        let y = if readings { 63. } else { 54. };
        if let Some(w) = outside {
            w.draw_sky(p, pos2(102., 102.), 106.);
            let font = crate::ui::widgets::fit_font(p, &w.city, 24., 144.);
            p.text(
                pos2(282., y),
                Align2::CENTER_CENTER,
                &w.city,
                font,
                color::variant::MUTED_SAVER,
            );
        }
        text(p, pos2(438., y), "AQI", 24., color::variant::MUTED_SAVER);
        let color = outside
            .as_ref()
            .map_or(color::READING_INACTIVE, |v| v.color);
        if readings {
            let temp = outside.as_ref().map_or("--", |v| v.temp.as_str());
            let index = outside
                .as_ref()
                .and_then(|v| v.aqi)
                .map_or_else(|| "--".into(), |v| v.to_string());
            // Use a neutral marker for outdoor temperature, independent of indoor comfort bands.
            let temp_color = if outside.is_some() {
                color::weather::LOW
            } else {
                color::READING_INACTIVE
            };
            for (x, value, tint) in [(282., temp, temp_color), (438., index.as_str(), color)] {
                p.text(
                    pos2(x, 110.),
                    Align2::CENTER_CENTER,
                    value,
                    FontId::new(48., din()),
                    WHITE,
                );
                self.led(p, x, 149., tint, true);
            }
        } else {
            if let Some(w) = outside {
                p.text(
                    pos2(282., 120.),
                    Align2::CENTER_CENTER,
                    &w.temp,
                    FontId::new(54., din()),
                    WHITE,
                );
            } else {
                for x in [245., 282.] {
                    self.image(p, "minus", x, 91.);
                }
            }
            self.led(p, 438., 120., color, false);
        }
    }

    pub(super) fn flip_sensors(&self, p: &Painter, face: &FlipFace) {
        let readings = face.readings.is_some();
        for (j, i) in [0, 1, 2, 4, 3].into_iter().enumerate() {
            let x = 80. + 140. * j as f32;
            let color = face.colors[i];
            sensor_label(
                face.locale,
                p,
                pos2(x, if readings { 578. } else { 568. }),
                i,
            );
            if let Some(values) = &face.readings {
                let value = &values[i];
                if value.len() > 5 || value.chars().any(char::is_alphabetic) {
                    text(p, pos2(x, 624.), value, 23., WHITE);
                } else {
                    p.text(
                        pos2(x, 624.),
                        Align2::CENTER_CENTER,
                        value,
                        FontId::new(48., din()),
                        WHITE,
                    );
                }
            }
            self.led(p, x, if readings { 664. } else { 635. }, color, readings);
        }
    }
}

#[cfg(test)]
mod tests;
