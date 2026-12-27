//! CGS1 Screen::SaverType. Clock and readings share the foreground snapshot.
use super::*;
use crate::locale::Key;
use std::{f32::consts::TAU, time::Duration};

mod eyes;
mod flip;
mod gpu;
use flip::{Card, Flap};

// The clock hands are transparent 720 x 720 sprites. Keep a one-pixel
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
    flaps: [Flap; 2],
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

/// Digit sprites are 94 x 190. Keep the 20 px gap and the hinge at y=360
/// identical for CPU blits, GPU faces and the moving flaps.
fn flip_glyphs(value: u16, center: usize) -> [(usize, usize, usize); 3] {
    [
        (usize::from(value / 10), center - 104, 265),
        (usize::from(value % 10), center + 10, 265),
        (10, center - 159, 339),
    ]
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
    sensor_label_at(locale, p, center, Align2::CENTER_CENTER, i);
}

fn sensor_label_at(locale: locale::Locale, p: &Painter, mut origin: Pos2, align: Align2, i: usize) {
    // The device's Roboto subset has no U+2082.
    let co2 = i == air_offsets::CO2;
    if co2 && align == Align2::CENTER_CENTER {
        origin.x -= 5.;
    }
    let label = p.text(
        origin,
        align,
        locale.text(LABELS[i]),
        FontId::proportional(24.),
        color::variant::MUTED_SAVER,
    );
    if co2 {
        p.text(
            pos2(label.right(), origin.y + 6.),
            Align2::LEFT_CENTER,
            "2",
            FontId::proportional(15.),
            color::variant::MUTED_SAVER,
        );
    }
}

fn gauge(p: &Painter, center: Pos2, radius: f32, top: Color32, bottom: Color32) {
    // Equal spacing on both sizes. Offset by half a step so no dot
    // straddles the boundary between temperature and humidity.
    let half = if radius < 60. { 15 } else { 18 };
    for i in 0..half {
        let turns = (i as f32 + 0.5) / (2 * half) as f32 - 0.25;
        let offset = direction(turns) * radius;
        p.circle_filled(center + offset, 2.5, top);
        p.circle_filled(center - offset, 2.5, bottom);
    }
}

// The clock and calendar change independently of the weather and sensor strip.
#[derive(PartialEq, Eq)]
pub(super) struct FlipFace {
    options: screen::options::Dial,
    outside: Option<forecast::Outside>,
    locale: locale::Locale,
    readings: Option<[String; 5]>,
    colors: [Color32; 5],
}

impl FlipFace {
    pub(super) fn same_header(&self, other: &Self) -> bool {
        self.options.hide_weather == other.options.hide_weather
            && self.outside == other.outside
            && self.readings.is_some() == other.readings.is_some()
    }
}

impl Egui {
    pub(super) fn flip_face(&self, app: &App) -> FlipFace {
        let prefs = &app.screen.prefs;
        let options = if prefs.saver == 2 {
            prefs.saver_options.flip
        } else {
            Default::default()
        };
        // Hidden values must not invalidate the cached face on a new sample.
        FlipFace {
            options,
            outside: if options.hide_weather {
                None
            } else {
                self.outside(app)
            },
            locale: prefs.locale,
            readings: (prefs.saver == 2).then(|| {
                std::array::from_fn(|i| {
                    if options.hidden[i] {
                        String::new()
                    } else {
                        self.saver_reading(app, i).to_owned()
                    }
                })
            }),
            colors: std::array::from_fn(|i| {
                if options.hidden[i] {
                    Color32::TRANSPARENT
                } else {
                    self.light_color(i)
                }
            }),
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
            self.saver_motion.eyes.sample(app, now);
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
                text(p, pos2(635., 610.), day, 30., color::variant::MUTED_SAVER);
                text(p, pos2(635., 654.), &number, 42., WHITE);
            } else {
                let readings = kind == 2;
                let label_y = if readings { 63. } else { 54. };
                text(
                    p,
                    pos2(618., label_y),
                    day,
                    24.,
                    color::variant::MUTED_SAVER,
                );
                p.text(
                    pos2(618., if readings { 110. } else { 120. }),
                    Align2::CENTER_CENTER,
                    number,
                    FontId::new(if readings { 48. } else { 54. }, din()),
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
        let options = app.screen.prefs.saver_options.analog;
        let weather = if options.hide_weather {
            None
        } else {
            self.outside(app)
        };
        if let Some(weather) = weather {
            weather.draw_sky(p, pos2(85., 85.), 88);
            let font = crate::ui::widgets::fit_font(p, &weather.temp, 48., 120.);
            p.text(
                pos2(635., 85.),
                Align2::CENTER_CENTER,
                &weather.temp,
                font,
                WHITE,
            );
            let center = pos2(85., 635.);
            gauge(p, center, 58., weather.color, weather.color);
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
            if options.hidden[i] {
                continue;
            }
            let color = self.light_color(i);
            gauge(p, center, 71., color, color);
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
        match (options.hidden[4], options.hidden[3]) {
            (false, false) => {
                gauge(p, climate, 71., self.light_color(4), self.light_color(3));
                p.line_segment(
                    [pos2(310., 505.), pos2(410., 505.)],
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
            }
            (true, true) => {}
            (temp_hidden, _) => {
                let (i, suffix) = if temp_hidden { (3, "%") } else { (4, "°") };
                let color = self.light_color(i);
                gauge(p, climate, 71., color, color);
                sensor_label(app.screen.prefs.locale, p, climate - vec2(0., 17.), i);
                text(
                    p,
                    climate + vec2(0., 16.),
                    &format!("{}{suffix}", self.saver_reading(app, i)),
                    30.,
                    WHITE,
                );
            }
        }
        if !app.screen.clock_unavailable {
            for (hand, turns) in self.hands.iter().zip(self.saver_motion.hands.turns) {
                hand.paint(p, turns);
            }
        }
    }

    pub(super) fn flip_background(&self, p: &Painter, face: &FlipFace) {
        for x in [190., 530.] {
            let texture = &self.icons["background_content"];
            p.image(
                texture.id(),
                Rect::from_center_size(pos2(x, 360.), vec2(312., 302.)),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
        }
        if !face.options.hide_weather {
            self.flip_weather(p, face);
        }
    }
    pub(super) fn flip_digits(&self, app: &App, frame: &mut [Pixel]) {
        let screen = &app.screen;
        if screen.clock_unavailable {
            return;
        }
        let [hour, minute] = flip_values(self.saver_seconds(app), screen.prefs.clock.h24);
        for (x, n) in [(190, hour), (530, minute)] {
            for (id, left, top) in flip_glyphs(n, x) {
                self.digits
                    .get(id)
                    .unwrap_or(&self.axis)
                    .draw(frame, left, top);
            }
        }
    }
    fn led(&self, p: &Painter, x: f32, y: f32, color: Color32, bar: bool) {
        let center = pos2(x, y);
        if bar {
            p.rect_filled(Rect::from_center_size(center, vec2(64., 6.)), 3., color);
        } else {
            p.image(
                self.icons["lattice"].id(),
                Rect::from_center_size(center, vec2(50., 50.)),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                color,
            );
        }
    }
    fn flip_weather(&self, p: &Painter, face: &FlipFace) {
        let readings = face.readings.is_some();
        let outside = &face.outside;
        let y = if readings { 63. } else { 54. };
        if let Some(w) = outside {
            w.draw_sky(p, pos2(102., 102.), 106);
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
        let visible = [0, 1, 2, 4, 3]
            .into_iter()
            .filter(|&i| !face.options.hidden[i]);
        let step = 700. / visible.clone().count().max(1) as f32;
        for (j, i) in visible.enumerate() {
            let x = 10. + step * (j as f32 + 0.5);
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
