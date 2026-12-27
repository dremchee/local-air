//! Sample the moving eyelids on a stationary halftone grid.
use super::*;
use air_offsets::{bands, CO2, PM25, TVOC};
mod activity;
mod light;
use crate::app::forecast::data::Sky;
use activity::{Activity, Change};
use light::{Reaction, Shadow};

#[derive(Default)]
pub(super) struct Face {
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
            options.sleep,
        );
    }

    fn update(
        &mut self,
        now: Duration,
        values: [Option<f64>; 5],
        china: bool,
        weather: Option<(Sky, i16)>,
        delay: screen::options::Sleep,
    ) {
        let mix = if self.start.is_none() {
            self.start = Some(now);
            1.
        } else {
            1. - (-4. * now.saturating_sub(self.last).as_secs_f32()).exp()
        };
        self.activity
            .advance(self.start.unwrap_or(now), self.last, now, delay);
        self.activity.observe(now, values, weather);
        self.last = now;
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
    }

    fn paint(&self, p: &Painter, level: f32, header: f32, glance: Option<(Change, f32)>) {
        let shift = 60. * header;
        let opening = ramp((level - 0.20) / 0.80);
        let dot_size = ramp(level / 0.60);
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
        for s in [-1., 1.] {
            let b = (t + 0.016 * s) % 10.7;
            let blink = [2.26, 4.97, 5.32, 9.36]
                .into_iter()
                .map(|a| pulse(b, a, a + 0.245, 0.084, 0.144))
                .fold(0., f32::max);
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
            let asym = interest * s;
            let offset = vec2(143. * s, asym * 15. + 8. * x.abs() * x * s + s * 22. * wary);
            let eye = center + rotate * (offset * 1.01);
            let angle = tilt + s * (tired * 0.16 + 0.038 * joy - 0.29 * squint - 0.13 * wary);
            let w = 91. * (1. + 0.07 * asym + 0.1 * joy - 0.045 * x * s);
            let height = 115.
                * (1. - 0.18 * asym + 0.02 * breath + 0.14 * focus - 0.68 * tired)
                * (1. - 0.66 * squint)
                * (1. - 0.32 * wary * s);
            let h = 14. + (1. - closed) * ((height.max(24.) - 14.) * (1. - smile) + smile * 18.);
            let curve = 54. * smile * (1. - closed) - 29. * (closed + tired) + 28. * squint;
            let inverse = egui::emath::Rot2::from_angle(-angle);
            let r = w.min(h) * 0.6;
            // Reject cells outside the rotated lid before evaluating the
            // distance field. The padding includes the soft edge and scale.
            let bounds =
                (inverse * vec2(w, 0.)).abs() + (inverse * vec2(0., h + curve.abs())).abs();
            dots(p, eye, bounds * 1.01 + vec2(10., 10.), dot_size, |delta| {
                let v = inverse * delta / 1.01;
                let x = v.x.abs() - w + r;
                let y = (v.y - curve * ((v.x / w).powi(2) - 0.42)).abs() - h + r;
                vec2(x.max(0.), y.max(0.)).length() + x.max(y).min(0.) - r
            });
            if joy > 0.05 {
                let lift = (t * 4. + s).sin();
                for (dx, dy, size) in [
                    (103., -93. + 10. * lift, 40. + 5. * lift),
                    (58., -137. - 6. * lift, 18.),
                ] {
                    let star = eye + rotate * vec2(s * dx, dy);
                    dots(p, star, egui::Vec2::splat(size + 8.), dot_size, |v| {
                        v.x.abs().max(v.y.abs()) + 2. * v.x.abs().min(v.y.abs()) - size * joy
                    });
                }
            }
        }
        if sleep > 0.5 {
            // Two small dotted Zs rise and fall with the resting lids.
            for (x, y, step) in [(520., 230., 9.), (584., 165., 13.)] {
                let origin = pos2(x, y + shift + breath * step * 0.6);
                for i in 0..5 {
                    for j in 0..5 {
                        if j == 0 || j == 4 || i + j == 4 {
                            let point = origin + vec2(i as f32, j as f32) * step;
                            p.circle_filled(
                                point,
                                step * 0.34 * dot_size * ramp(2. * sleep - 1.),
                                WHITE,
                            );
                        }
                    }
                }
            }
        }
    }
}

// Approximate a 4 px blur in distance space. Coverage controls area alone.
fn dots(
    p: &Painter,
    center: Pos2,
    extent: egui::Vec2,
    scale: f32,
    distance: impl Fn(egui::Vec2) -> f32,
) {
    let cells = |c: f32, extent: f32| {
        ((c - extent) / 20.).ceil() as i32..=((c + extent) / 20.).floor() as i32
    };
    for j in cells(center.y, extent.y) {
        for i in cells(center.x, extent.x) {
            let point = pos2(i as f32 * 20., j as f32 * 20.);
            let radius = 6.65 * scale * ramp(0.5 - distance(point - center) / 16.).sqrt();
            if radius >= 0.5 {
                p.circle_filled(point, radius, WHITE);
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

    pub(in crate::ui) fn paint_eyes(&self, app: &App, p: &Painter, level: f32) {
        let face = &self.saver_motion.eyes;
        use screen::options::Clock;
        let prefs = &app.screen.prefs;
        let options = &prefs.saver_options;
        let clock_alpha = match options.clock {
            _ if app.screen.clock_unavailable => 0.,
            Clock::Never => 0.,
            Clock::Always => 1.,
            Clock::Wake => face
                .activity
                .header(face.start.unwrap_or(face.last), face.last),
        };
        let glance = face.activity.glance(face.last);
        let reading = options.visible_reading(prefs).and_then(|default| {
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
        face.paint(p, level, header, glance);
        let painter = |opacity| {
            let mut section = p.clone();
            section.multiply_opacity(level * opacity);
            section
        };
        let y = 76.;
        if clock_alpha > 0. {
            let p = painter(clock_alpha);
            let clock = self.header_clock(app);
            let font = widgets::fit_font(&p, &clock, 64., 256.);
            p.text(pos2(360., y), Align2::CENTER_CENTER, clock, font, WHITE);
        }
        if let Some((sky, temp)) = face.weather {
            let p = painter(1.);
            forecast::sky::draw(&p, pos2(64., y), 68, sky);
            let temp = forecast::view::temperature(prefs, temp);
            let font = widgets::fit_font(&p, &temp, 36., 110.);
            p.text(pos2(108., y), Align2::LEFT_CENTER, temp, font, WHITE);
        }
        if let Some((sensor, value, unit)) = reading {
            let p = painter(1.);
            sensor_label(prefs.locale, &p, pos2(602., 56.), sensor);
            let reading = format!("{value} {unit}");
            let font = widgets::fit_font(&p, &reading, 30., 176.);
            p.text(pos2(602., 91.), Align2::CENTER_CENTER, reading, font, WHITE);
        }
    }
}

#[cfg(test)]
mod tests;
