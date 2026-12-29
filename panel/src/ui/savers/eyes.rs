//! Monochrome eyes on a stationary light matrix.
use super::*;
use air_offsets::{bands, CO2, PM25, TVOC};
mod activity;
mod grid;
mod light;
use crate::app::forecast::data::Sky;
use activity::{Activity, Change};
use light::{Reaction, Shadow};

#[derive(Default)]
pub(super) struct Face {
    grid: std::cell::RefCell<grid::Grid>,
    start: Option<Duration>,
    last: Duration,
    shadow: Shadow,
    activity: Activity,
    weather: Option<(Sky, i16)>,
    greeting: Option<Duration>,
    focus: Option<Duration>,
    light_focuses: u32,
    light_winks: u32,
    elevated: bool,
    tired: f32,
    squint: f32,
    wary: f32,
}

fn ramp(t: f32) -> f32 {
    let v = t.clamp(0., 1.);
    v * v * (3. - 2. * v)
}

fn pulse(t: f32, start: f32, end: f32, rise: f32, fall: f32) -> f32 {
    ramp((t - start) / rise) * ramp((end - t) / fall)
}

impl Face {
    fn greet(&mut self, now: Duration) -> bool {
        if self
            .greeting
            .is_none_or(|at| now.saturating_sub(at) >= Duration::from_secs(6))
        {
            self.greeting = Some(now);
            self.focus = None;
            return true;
        }
        false
    }

    fn poll_light(&mut self, now: Duration, read: impl FnOnce() -> Option<u32>) {
        match self.shadow.poll(now, read) {
            Some(Reaction::Wink) if self.greet(now) => {
                self.activity.presence = Some(now);
                self.light_winks += 1;
            }
            Some(Reaction::Focus)
                if self
                    .focus
                    .into_iter()
                    .chain(self.greeting)
                    .all(|at| now.saturating_sub(at) >= Duration::from_secs(6)) =>
            {
                self.activity.presence = Some(now);
                self.focus = Some(now);
                self.light_focuses += 1;
            }
            _ => {}
        }
    }

    pub(super) fn sample(&mut self, app: &App, now: Duration) {
        let prefs = &app.screen.prefs;
        let options = &prefs.saver_options;
        // The glances and header share one forecast snapshot. Keep the raw
        // temperature so a change of display units cannot trigger a glance.
        self.weather = if options.weather && !app.screen.clock_unavailable && app.has_summary() {
            app.forecast
                .home_report(&app.screen)
                .and_then(|report| report.hourly.first())
                .map(|hour| (hour.sky, hour.temp))
        } else {
            None
        };
        let values = std::array::from_fn(|i| {
            if options.changes && !prefs.hidden_cards[i] {
                app.adjusted_value(i)
            } else {
                None
            }
        });
        self.update(
            now,
            values,
            prefs.units.china,
            self.weather.filter(|_| options.changes),
            options,
        );
    }

    fn update(
        &mut self,
        now: Duration,
        values: [Option<f64>; 5],
        china: bool,
        weather: Option<(Sky, i16)>,
        options: &screen::options::Options,
    ) {
        let mix = if self.start.is_none() {
            self.start = Some(now);
            1.
        } else {
            1. - (-4. * now.saturating_sub(self.last).as_secs_f32()).exp()
        };
        self.activity.observe(now, values, weather);
        let ease = |v: &mut f32, i: usize, low: f64, span: f64| {
            let target = ((values[i].unwrap_or(low) - low) / span).clamp(0., 1.);
            *v += (target as f32 - *v) * mix;
        };
        let pm = if china { bands::PM25_CN } else { bands::PM25 };
        ease(&mut self.tired, CO2, bands::CO2[0], 2000.);
        ease(&mut self.squint, PM25, pm[0], 70.);
        ease(&mut self.wary, TVOC, bands::TVOC[1], 1000.);
        match values[CO2] {
            Some(v) if v >= 1400. => self.elevated = true,
            Some(v) if v <= bands::CO2[0] && self.elevated => {
                self.elevated = false;
                self.greet(now);
            }
            None => self.elevated = false,
            _ => {}
        }
        self.activity.advance(
            self.start.unwrap_or(now),
            self.last,
            now,
            options,
            self.greeting,
        );
        self.last = now;
    }

    fn draw_eyes(
        &self,
        grid: &mut grid::Grid,
        level: f32,
        header: f32,
        glance: Option<(Change, f32)>,
    ) {
        let shift = 60. * header;
        let opening = ramp((level - 0.20) / 0.80);
        let t = self
            .last
            .saturating_sub(self.start.unwrap_or_default())
            .as_secs_f32()
            + 1.25;
        let age = self
            .greeting
            .map_or(10., |at| self.last.saturating_sub(at).as_secs_f32());
        let hello = pulse(age, 0., 1.85, 0.14, 0.45);
        let focus = self.focus.map_or(0., |at| {
            pulse(
                self.last.saturating_sub(at).as_secs_f32(),
                0.,
                1.45,
                0.20,
                0.46,
            )
        });
        // Both light gestures look straight ahead, independent of room layout.
        let (side, event) = match glance {
            Some((Change::Weather, amount)) => (-1., amount),
            Some((Change::Room(_), amount)) => (1., amount),
            None => (0., 0.),
        };
        let glance = event * (1. - hello.max(focus));
        let sleep = self.activity.sleep() * (1. - event.max(hello).max(focus));
        let attention = hello.max(focus).max(sleep).max(glance);
        let joy = opening * pulse(age, 0.48, 1.78, 0.27, 0.52);
        let tired = self.tired * (1. - attention);
        let squint = self.squint * (1. - attention);
        let wary = self.wary * (1. - attention);
        let interest = (1. - tired.max(squint).max(wary))
            * (1. - attention)
            * (0.38 + 0.62 * pulse(t % 8., 0., 4., 0.65, 0.64));
        let g = t % 14.5;
        let look = |a, b| pulse(g, a, b, 0.22, 0.24);
        let wake = (1. - 0.6 * tired) * (1. - attention);
        let gx = 0.53 * look(0.45, 2.1) - 0.68 * look(3.2, 5.35)
            + 0.34 * look(7., 9.)
            + 0.72 * look(10.6, 13.);
        let x = side * 0.94 * glance
            + wake * (gx * (1. - wary) + wary * 0.8 * (5. * (2.4 * t).sin()).tanh());
        let y = -0.72 * glance
            + wake * (-0.21 * look(0.62, 2.3) + 0.25 * look(3.3, 4.7) - 0.56 * look(9.9, 12.7));
        let breath = (t * 1.72).sin();
        let hop = joy * (age * 5.4 - 3.).sin().max(0.).powi(3);
        let center = pos2(
            360. + 56. * x,
            352. + shift + 5. * breath - 16. * hop + 22. * tired + 53. * y,
        );
        let tilt = -0.07 * interest + 0.022 * x + 0.03 * hop;
        let rotate = egui::emath::Rot2::from_angle(tilt);
        let b = t % 10.7;
        let blink = [2.26, 4.97, 5.32, 9.36]
            .into_iter()
            .map(|a| pulse(b, a, a + 0.245, 0.084, 0.144))
            .fold(0., f32::max);
        // Air quality affects the expression without stretching one eye more than the other.
        let height =
            128. * (1. + 0.02 * breath + 0.14 * focus - 0.68 * tired) * (1. - 0.66 * squint);
        for s in [-1., 1.] {
            let wink = if s > 0. {
                pulse(age, 0., 0.68, 0.105, 0.2)
            } else {
                0.
            };
            let closed = (blink * (1. - attention))
                .max(wink)
                .max(sleep)
                .max(1. - opening);
            let smile = joy * (1. - wink);
            let offset = vec2(138. * s, s * 6. * (interest + wary));
            let eye = center + offset;
            let angle = tilt + s * (tired * 0.16 - 0.024 - 0.29 * squint - 0.13 * wary);
            let scale = if s > 0. { 0.95 } else { 1. };
            let open = (1. - closed) * (1. - smile);
            let w = 93. + open * ((102. + 2. * breath) * scale - 93.);
            let h = 17. + open * ((height * scale).max(24.) - 17.);
            let curve = 52. * smile + 34. * wink - 34. * sleep - 29. * tired + 28. * squint;
            let inverse = egui::emath::Rot2::from_angle(-angle);
            let r = w.min(h) * 0.72;
            let bounds =
                (inverse * vec2(w, 0.)).abs() + (inverse * vec2(0., h + curve.abs())).abs();
            grid.stamp(eye, bounds, |delta| {
                let v = inverse * delta;
                let dx = v.x.abs() - w + r;
                let dy = (v.y - curve * ((v.x / w).powi(2) - 0.42)).abs() - h + r;
                vec2(dx.max(0.), dy.max(0.)).length() + dx.max(dy).min(0.) - r
            });
            if joy > 0.05 {
                let lift = (t * 4. + s).sin();
                for (dx, dy, size) in [
                    (103., -93. + 10. * lift, 40. + 5. * lift),
                    (58., -137. - 6. * lift, 18.),
                ] {
                    let star = eye + rotate * vec2(s * dx, dy);
                    grid.stamp(star, egui::Vec2::splat(size), |v| {
                        v.x.abs().max(v.y.abs()) + 2. * v.x.abs().min(v.y.abs()) - size * joy
                    });
                }
            }
        }
        if sleep > 0.5 {
            let brightness = ramp(2. * sleep - 1.);
            for (x, y, width) in [(466., 250., 4), (555., 160., 5)] {
                grid.sleep_mark(pos2(x, y + shift + breath * 7.), width, brightness);
            }
        }
    }
}

impl Egui {
    pub fn poll_eyes_light(
        &mut self,
        app: &App,
        now: Duration,
        read: impl FnOnce() -> Option<u32>,
    ) {
        if app.screen.mode == screen::Mode::Saver
            && app.screen.prefs.eyes
            && app.screen.prefs.saver_options.shadow
            && self.saver_motion.kind == Some(screen::EYES)
        {
            self.saver_motion.eyes.poll_light(now, read);
        }
    }

    /// Session counters for the existing RAM heartbeat. CO₂ greetings are excluded.
    pub fn eyes_light_status(&self, app: &App) -> Option<(u32, u32, u32)> {
        let face = &self.saver_motion.eyes;
        if app.screen.mode != screen::Mode::Saver || !app.screen.prefs.eyes {
            return None;
        }
        Some((face.shadow.baseline?, face.light_focuses, face.light_winks))
    }

    fn reading_icon(&self, app: &App, p: &Painter, center: Pos2, sensor: usize) {
        use crate::Sensor;
        let tint = self.sensor_color(app, sensor).lerp_to_gamma(WHITE, 0.32);
        let name = match SENSORS[sensor] {
            Sensor::Humidity => "humidity",
            Sensor::Temperature => "temperature",
            Sensor::Co2 => "dialog-air",
            Sensor::Pm25 => {
                for (x, y, radius) in [
                    (-12., -11., 3.5),
                    (3., -15., 4.5),
                    (15., -5., 3.5),
                    (-2., -1., 5.),
                    (-15., 6., 4.),
                    (11., 10., 4.5),
                    (-4., 15., 3.),
                ] {
                    p.circle_filled(center + vec2(x, y), radius, tint);
                }
                return;
            }
            Sensor::Tvoc => {
                let stroke = egui::Stroke::new(3.2_f32, tint);
                for offset in [vec2(0., -16.), vec2(-14., 9.), vec2(14., 9.)] {
                    p.line_segment([center + offset * 0.34, center + offset * 0.74], stroke);
                    p.circle_stroke(center + offset, 4.2, stroke);
                }
                p.circle_stroke(center, 5.5, stroke);
                return;
            }
        };
        let mut icon = self.icon(name);
        icon.size = vec2(46., 46.);
        icon.tint = tint;
        icon.paint(p, center - icon.size * 0.5);
    }

    pub(in crate::ui) fn paint_eyes(&self, app: &App, p: &Painter, level: f32) {
        let face = &self.saver_motion.eyes;
        use screen::options::Clock;
        let prefs = &app.screen.prefs;
        let options = &prefs.saver_options;
        let local = self.display_time(app);
        let dots = if local.is_some_and(|t| t.second() % 2 == 1) {
            0.22
        } else {
            1.
        };
        let clock_alpha = match options.clock {
            _ if local.is_none() => 0.,
            Clock::Never => 0.,
            Clock::Always => 1.,
            Clock::Wake => face
                .activity
                .header(face.start.unwrap_or(face.last), face.last),
        };
        let mix = if local.is_some() {
            face.activity.clock_mix
        } else {
            0.
        };
        let eyes = 1. - ramp(mix / 0.6);
        let digits = ramp((mix - 0.4) / 0.6);
        let glance = face.activity.glance(face.last);
        let reading = options
            .visible_reading(prefs)
            .filter(|_| eyes > 0.)
            .and_then(|default| {
                let sensor = match glance {
                    Some((Change::Room(i), _))
                        if !prefs.hidden_cards[i] && app.station.values[i].value.is_some() =>
                    {
                        i
                    }
                    _ => default,
                };
                let (_, value, unit) = app.readings().nth(sensor)?;
                Some((sensor, value?, unit))
            });
        // Only a visible header needs space. Follow the clock fade when it is alone.
        let header = if face.weather.is_some() || reading.is_some() {
            1.
        } else {
            clock_alpha
        };
        let mut grid = face.grid.borrow_mut();
        grid.clear(options.grid);
        if eyes > 0. {
            face.draw_eyes(&mut grid, level, header, glance);
        }
        let sleeping = local.filter(|_| mix > 0.);
        if let Some(now) = sleeping {
            let time = flip_values(
                u32::from(now.hour()) * 3600 + u32::from(now.minute()) * 60,
                prefs.clock.h24,
            );
            grid.clock(time, eyes, digits, options.date || !prefs.clock.h24, dots);
        }
        grid.paint(p, face.last, level, header * eyes);
        let painter = |opacity| {
            let mut section = p.clone();
            section.multiply_opacity(level * opacity);
            section
        };
        let y = 76.;
        if let Some(now) = local.filter(|_| clock_alpha > 0.) {
            let mut caption = String::new();
            if options.date {
                let day = prefs
                    .locale
                    .weekday(now.weekday().number_days_from_monday() as usize);
                caption = format!("{day}  {}", prefs.locale.date(now, false));
            }
            if eyes > 0. {
                let p = painter(clock_alpha * eyes);
                let clock = prefs
                    .clock
                    .localized_time(prefs.locale, now.hour(), now.minute());
                let font = widgets::fit_font(&p, &clock, 64., 256.);
                let mut job = egui::text::LayoutJob::default();
                let (hour, minute) = clock
                    .split_once(':')
                    .expect("localized_time includes a colon");
                for (part, color) in [
                    (hour, WHITE),
                    (":", WHITE.linear_multiply(dots)),
                    (minute, WHITE),
                ] {
                    job.append(part, 0., egui::TextFormat::simple(font.clone(), color));
                }
                let galley = p.layout_job(job);
                p.galley(pos2(360., y) - galley.size() * 0.5, galley, WHITE);
                if options.date {
                    text(
                        &p,
                        pos2(360., y + 52.),
                        &caption,
                        24.,
                        color::variant::MUTED_SAVER,
                    );
                }
            }
            if digits > 0. {
                if !prefs.clock.h24 {
                    if options.date {
                        caption.push_str("   ");
                    }
                    caption.push_str(prefs.locale.text(if now.hour() < 12 {
                        Key::Am
                    } else {
                        Key::Pm
                    }));
                }
                if !caption.is_empty() {
                    text(
                        &painter(digits),
                        pos2(360., 510.),
                        &caption,
                        44.,
                        color::variant::MUTED_SAVER,
                    );
                }
            }
        }
        if eyes == 0. {
            return;
        }
        let value_size = 32.;
        let value_offset = vec2(33., 0.);
        if let Some((sky, temp)) = face.weather {
            let p = painter(eyes);
            let center = pos2(55., y);
            forecast::sky::draw(&p, center, 48, sky);
            let temp = forecast::view::temperature(prefs, temp);
            let font = widgets::fit_font(&p, &temp, value_size, 110.);
            p.text(
                center + value_offset,
                Align2::LEFT_CENTER,
                temp,
                font,
                WHITE,
            );
        }
        if let Some((sensor, value, unit)) = reading {
            let p = painter(eyes);
            let center = pos2(525., y);
            self.reading_icon(app, &p, center, sensor);
            let reading = format!("{value} {unit}");
            let font = widgets::fit_font(&p, &reading, value_size, 140.);
            p.text(
                center + value_offset,
                Align2::LEFT_CENTER,
                reading,
                font,
                WHITE,
            );
        }
    }
}

#[cfg(test)]
mod tests;
