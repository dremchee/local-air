use super::{data::Report, *};
use crate::weather_provider::Kind;
use crate::{datetime::Clock, locale::Locale, screen::Preferences};
use air_ui::widget::chart::Capsule;
use egui::Stroke;

const WHITE: Color32 = Color32::WHITE;

thread_local! {
    // While the chart is rendered into scroll tiles, every label is drawn
    // and recorded. The strip hides the ones a screen edge cuts.
    static LABELS: std::cell::RefCell<Option<Vec<Rect>>> = const { std::cell::RefCell::new(None) };
}

fn text(p: &Painter, x: f32, y: f32, size: f32, width: f32, s: &str, c: Color32) {
    let font = widgets::fit_font(p, s, size, width);
    let galley = p.layout_no_wrap(s.to_owned(), font, c);
    let start = pos2(x, y) - galley.size() * 0.5;
    let rect = Rect::from_min_size(start, galley.size());
    let recorded = LABELS.with_borrow_mut(|labels| labels.as_mut().map(|l| l.push(rect)).is_some());
    // Never let the right edge change a temperature such as -10° into a
    // reading of 0°. At the left edge labels sink into the shadow. The strip
    // hides the labels it records itself.
    if recorded || start.x + galley.size().x <= SIDE as f32 {
        p.galley(start, galley, c);
    }
}

/// A header label that ends at `right`, vertically centred on `y`.
fn text_right(p: &Painter, right: f32, y: f32, size: f32, width: f32, s: &str, c: Color32) {
    let font = widgets::fit_font(p, s, size, width);
    let galley = p.layout_no_wrap(s.to_owned(), font, c);
    let size = galley.size();
    p.galley(pos2(right - size.x, y - size.y * 0.5), galley, c);
}

const PLOT_TOP: usize = 120;
const PLOT_BOTTOM: usize = 610;

/// Everything the rendered chart depends on.
#[derive(PartialEq)]
pub(in crate::ui) struct ChartKey {
    aqi: bool,
    daily: bool,
    revision: u64,
    prefs: Preferences,
}

/// The header and the period switch around a settled chart.
#[derive(PartialEq)]
pub(in crate::ui) struct ChromeKey {
    chart: ChartKey,
    live: bool,
    kind: Kind,
}

fn chart(p: &Painter, prefs: &Preferences, report: &Report, x0: f32, aqi: bool, daily: bool) {
    let plot = p.with_clip_rect(Rect::from_min_max(
        pos2(0., PLOT_TOP as f32),
        pos2(SIDE as f32, PLOT_BOTTOM as f32),
    ));
    if daily {
        days(&plot, prefs, report, x0, aqi);
    } else {
        hours(&plot, prefs, report, x0, aqi);
    }
}

impl Egui {
    /// Seed an entirely local weather bulletin for GPU scene comparisons.
    #[cfg(any(test, feature = "gpu-bench"))]
    #[doc(hidden)]
    pub fn gpu_sample_forecast(&mut self, app: &mut App, daily: bool, aqi: bool) {
        use data::{Day, Hour, Sky};
        let now = 1_797_411_600;
        let sky = [
            Sky::Sun,
            Sky::PartlyCloudy,
            Sky::Cloud,
            Sky::Snow,
            Sky::Rain,
        ];
        let report = Report {
            city: crate::location::Selection::from_key("Europe/Moscow"),
            place_name: None,
            issued_s: now,
            clock_s: now,
            hourly: (0..24)
                .map(|i| Hour {
                    at_s: now + i as i64 * 3600,
                    temp: -12 + (i % 7) as i16,
                    sky: sky[i % sky.len()],
                    aqi: Some(40 + (17 * i % 120) as u16),
                })
                .collect(),
            daily: (0..15)
                .map(|i| Day {
                    at_s: now - 12 * 3600 + i as i64 * 86400,
                    low: -12 - (i % 5) as i16,
                    high: -4 + (i % 7) as i16,
                    day: Some(sky[i % sky.len()]),
                    night: Some(Sky::Moon),
                    aqi_min: Some(30 + (9 * i % 60) as u16),
                    aqi_max: Some(90 + (23 * i % 130) as u16),
                })
                .collect(),
            uv: Some(1),
            next_uv: Some(2),
        };
        app.forecast.source = Source::Replay(Some(now));
        app.set_forecast(Some(State::Ready(Box::new(report))));
        app.open_forecast_chart(aqi, daily);
    }

    fn chart_report<'a>(&self, app: &'a App) -> Option<&'a Report> {
        let panel = &app.forecast;
        let Some(State::Ready(report)) = &panel.state else {
            return None;
        };
        (app.navigation.page == Page::Forecast
            && panel.available()
            && matches!(panel.view, View::Weather | View::Aqi)
            && !report.daily.is_empty())
        .then_some(report.as_ref())
    }

    /// Copy the hourly or daily chart from cached tiles. Returns false when
    /// the page shows no chart, so the direct renderer draws it.
    pub(in crate::ui) fn draw_forecast_strip(&mut self, app: &App, frame: &mut [Pixel]) -> bool {
        let offset = app.visual_scroll();
        if self.chart_report(app).is_none() || super::strip::disabled() {
            self.forecast_strip = None;
            self.forecast_chrome = None;
            return false;
        }
        let panel = &app.forecast;
        let key = ChartKey {
            aqi: panel.view == View::Aqi,
            daily: panel.daily,
            revision: panel.revision,
            prefs: app.screen.prefs,
        };
        let (aqi, daily) = (key.aqi, key.daily);
        let height = PLOT_BOTTOM - PLOT_TOP;
        let mut strip = self
            .forecast_strip
            .take()
            .and_then(|s| s.reuse(&key, PLOT_TOP, height))
            .unwrap_or_else(|| super::strip::Strip::new(key, PLOT_TOP, height));
        self.draw_strip(frame, &mut strip, offset as isize, |ui, p, shift| {
            let Some(report) = ui.chart_report(app) else {
                return Vec::new();
            };
            LABELS.set(Some(Vec::new()));
            let x0 = MARGIN + WIDTH / 2. - shift;
            chart(p, &app.screen.prefs, report, x0, aqi, daily);
            LABELS.take().unwrap_or_default()
        });
        self.forecast_strip = Some(strip);
        self.draw_forecast_chrome(app, frame, aqi, daily);
        true
    }

    /// Scrolled chart content sinks into a shadow at the left edge.
    pub(in crate::ui) fn shade_forecast(&self, app: &App, frame: &mut [Pixel]) {
        if app.navigation.page != Page::Forecast
            || app.screen.mode != crate::screen::Mode::Active
            || app.power != crate::system::Power::Closed
            || self.chart_report(app).is_none()
        {
            return;
        }
        let strength = app.visual_scroll() / super::strip::SHADE as f32;
        super::strip::shade_left_edge(
            frame,
            PLOT_TOP,
            PLOT_BOTTOM - PLOT_TOP,
            strength,
            super::layers::PANEL_BACKGROUND,
        );
    }

    /// Copy the header and the switch while the switch is not moving.
    fn draw_forecast_chrome(&mut self, app: &App, frame: &mut [Pixel], aqi: bool, daily: bool) {
        let settled = app
            .navigation
            .motion
            .segment_position(Segments::Forecast, daily)
            == f32::from(u8::from(daily));
        let panel = &app.forecast;
        let key = ChromeKey {
            chart: ChartKey {
                aqi,
                daily,
                revision: panel.revision,
                prefs: app.screen.prefs,
            },
            live: panel.live(),
            kind: app.editors.weather.current().kind,
        };
        let cached = self.forecast_chrome.take().filter(|(k, _)| *k == key);
        if !settled {
            return;
        }
        let pixels = match cached {
            Some((_, pixels)) => pixels,
            None => {
                // The page draws only its chrome while the strip is set and
                // no chrome is cached.
                let mut pixels = frame.to_vec();
                self.raster_band(&mut pixels, 0, |ui, p| {
                    ui.forecast_page(app, p);
                });
                pixels
            }
        };
        let band = PLOT_TOP * SIDE..PLOT_BOTTOM * SIDE;
        frame[..band.start].copy_from_slice(&pixels[..band.start]);
        frame[band.end..].copy_from_slice(&pixels[band.end..]);
        self.forecast_chrome = Some((key, pixels));
    }
}

// Both sources provide an index. Never interpret it as a particle concentration.
const LEVELS: [(u16, u32); 6] = [
    (50, 0x00e400),
    (100, 0xffd600),
    (150, 0xff7e00),
    (200, 0xff3030),
    (300, 0xcc0065),
    (u16::MAX, 0x9c183a),
];
fn tint(aqi: u16) -> Color32 {
    quality::color(LEVELS.iter().find(|(limit, _)| aqi <= *limit).unwrap().1)
}

fn temperature(prefs: &Preferences, n: i16) -> String {
    crate::ui::degrees(prefs.units.convert(Sensor::Temperature, n.into()))
}

fn place_clock(prefs: &Preferences, report: &Report) -> ForecastClock {
    ForecastClock::for_city(report.city).unwrap_or(ForecastClock::Device(prefs.clock))
}

fn index_text(value: Option<u16>) -> String {
    value.map_or_else(|| "—".into(), |v| v.to_string())
}

#[derive(PartialEq, Eq)]
pub(in crate::ui) struct Outside {
    sky: data::Sky,
    pub city: String,
    pub temp: String,
    pub aqi: Option<u16>,
    pub color: Color32,
}

impl Outside {
    pub(in crate::ui) fn draw_sky(&self, p: &Painter, center: Pos2, size: u16) {
        sky::draw(p, center, size, self.sky);
    }
}

impl Egui {
    pub(in crate::ui) fn outside(&self, app: &App) -> Option<Outside> {
        let panel = &app.forecast;
        let prefs = &app.screen.prefs;
        if !panel.live() {
            return None;
        }
        let r = panel.home_report(&app.screen)?;
        let current = &r.hourly[0];
        Some(Outside {
            sky: current.sky,
            city: r
                .label_override()
                .unwrap_or_else(|| r.city.label(prefs.locale))
                .to_owned(),
            temp: temperature(prefs, current.temp),
            aqi: current.aqi,
            color: current.aqi.map_or(color::READING_INACTIVE, tint),
        })
    }

    pub(in crate::ui) fn home_summary(&self, app: &App, p: &Painter) {
        let panel = &app.forecast;
        let screen = &app.screen;
        let prefs = &screen.prefs;
        // The instrument's clock follows display settings even when the
        // selected forecast city is in another time zone.
        let at = self.display_time(app);
        let report = at.and_then(|_| panel.home_report(screen));
        summary(p, prefs, report, at, 125.);
        // SummaryView leaves the middle column of the last row free.
        if panel.demo_clock().is_some() {
            text(
                p,
                360.,
                588.,
                24.,
                146.,
                prefs.locale.text(Key::ForecastDemo),
                color::weather::LOW,
            );
        } else if report.is_some() && panel.live() {
            self.weather_credit(app, p, 360., 588., false);
        }
    }

    /// The forecast source centred on `y`. In a page header, `caption` puts
    /// a note under it that says what the name is, and both end at `x`.
    fn weather_credit(&self, app: &App, p: &Painter, x: f32, y: f32, caption: bool) {
        let locale = app.screen.prefs.locale;
        let name = match app.editors.weather.current().kind {
            Kind::Local => locale.text(Key::WeatherLocal),
            Kind::Json => locale.text(Key::WeatherJson),
            Kind::WeatherApi => "WeatherAPI.com",
            Kind::Wttr => "wttr.in",
            Kind::VisualCrossing => "Visual Crossing",
            Kind::PirateWeather => "Pirate Weather",
            Kind::MetNorway => "MET Norway",
            // Text credit per the OpenWeather guide: no logo, so no brand licence is needed.
            Kind::OpenWeather => "Weather data © OpenWeather",
            _ => "Open-Meteo",
        };
        if caption {
            // Leave room for the page title on the left.
            let width = x - 440.;
            text_right(p, x, y - 13., 23., width, name, color::weather::LOW);
            text_right(
                p,
                x,
                y + 15.,
                17.,
                width,
                locale.text(Key::WeatherProvider),
                color::variant::MUTED_COOL,
            );
        } else {
            text(p, x, y, 23., 194., name, color::weather::LOW);
        }
    }

    pub(in crate::ui) fn forecast_page(&self, app: &App, p: &Painter) -> bool {
        if app.navigation.page != Page::Forecast {
            return false;
        }
        // The background pass already copied the header, chart and switch.
        if !self.gpu_active() && self.forecast_strip.is_some() && self.forecast_chrome.is_some() {
            return true;
        }
        let panel = &app.forecast;
        let prefs = &app.screen.prefs;
        let locale = prefs.locale;
        let title = locale.text(match panel.view {
            View::Weather => Key::ForecastWeather,
            View::Aqi | View::About => Key::ForecastAqi,
        });
        air_ui::widget::Header::new(title, self.icon("back"))
            .width(if panel.live() { 288. } else { 335. })
            .paint(p);
        let fix = |p: &Painter| {
            if let Some((label, _)) = app.forecast_fix() {
                widgets::Button::Primary.paint(p, FIX, label, true);
            }
        };
        if !panel.available() {
            text(
                p,
                360.,
                360.,
                32.,
                640.,
                locale.text(Key::ForecastNotConfigured),
                color::variant::MUTED_COOL,
            );
            fix(p);
            return true;
        }
        if panel.live() {
            let area = app.credit_area();
            self.weather_credit(app, p, area.max.x, 60., true);
        } else {
            p.rect_filled(
                Rect::from_center_size(pos2(534., 60.), vec2(128., 46.)),
                23.,
                settings::SURFACE,
            );
            text(
                p,
                534.,
                60.,
                24.,
                109.,
                locale.text(Key::ForecastDemo),
                color::weather::LOW,
            );
        }
        let report = match &panel.state {
            Some(State::Ready(data)) => data,
            status => {
                let key = match status {
                    Some(State::Loading) => Key::ForecastLoading,
                    Some(State::NoCity) => Key::ForecastChooseCity,
                    Some(State::NoClock) => Key::ClockWait,
                    Some(State::Offline) => Key::ForecastOffline,
                    Some(State::Stale) => Key::ForecastStale,
                    Some(State::Unsupported) => Key::ForecastUnsupported,
                    _ => Key::ForecastError,
                };
                text(
                    p,
                    360.,
                    360.,
                    32.,
                    640.,
                    locale.text(key),
                    color::variant::MUTED_COOL,
                );
                fix(p);
                return true;
            }
        };
        match panel.view {
            View::About => about(p, locale, report.hourly[0].aqi),
            View::Weather | View::Aqi if report.daily.is_empty() => {
                text(
                    p,
                    360.,
                    360.,
                    32.,
                    620.,
                    locale.text(Key::WeatherCurrentOnly),
                    color::variant::MUTED_COOL,
                );
                // WeatherAPI.com terms require this notice wherever its data is shown.
                if app.editors.weather.current().kind == Kind::WeatherApi {
                    typography::NOTE
                        .layout(
                            p,
                            locale.text(Key::WeatherApiDisclaimer),
                            600.,
                            color::variant::MUTED_COOL,
                        )
                        .paint(p, pos2(60., 420.));
                }
            }
            View::Weather | View::Aqi => {
                if panel.view == View::Aqi {
                    air_ui::widget::InfoButton::paint(p);
                }
                if self.gpu_active() || self.forecast_strip.is_none() {
                    let x0 = MARGIN + WIDTH / 2. - app.visual_scroll();
                    chart(p, prefs, report, x0, panel.view == View::Aqi, panel.daily);
                    if self.gpu_active() {
                        strip::paint_left_shade(p, app.visual_scroll(), PLOT_TOP, PLOT_BOTTOM);
                    }
                }
                self.segments(app, p, Segments::Forecast, panel.daily, 0.);
            }
        }
        true
    }
}

fn summary(
    p: &Painter,
    prefs: &Preferences,
    report: Option<&Report>,
    at: Option<time::OffsetDateTime>,
    date_y: f32,
) {
    let locale = prefs.locale;
    let clock = prefs.clock;
    let date = at.map_or_else(|| "—".into(), |t| locale.date(t, true));
    text(
        p,
        360.,
        date_y,
        30.,
        560.,
        &date,
        color::variant::MUTED_COOL,
    );
    let digits = at.map_or_else(
        || crate::datetime::NO_CLOCK.to_owned(),
        |t| {
            let hour = if clock.h24 {
                t.hour()
            } else {
                (t.hour() + 11) % 12 + 1
            };
            Clock { h24: true, ..clock }.time_text(hour, t.minute())
        },
    );
    let bounds = p.text(
        pos2(360., date_y + 108.),
        Align2::CENTER_CENTER,
        digits,
        FontId::new(200., din()),
        WHITE,
    );
    if let Some(at) = at.filter(|_| !clock.h24) {
        let period = locale.text(if at.hour() < 12 { Key::Am } else { Key::Pm });
        widgets::fit_label(
            p,
            bounds.right() + 14.,
            date_y + 55.,
            Align2::LEFT_CENTER,
            period,
            color::variant::MUTED_COOL,
            112.,
        );
    }
    let city = report.map_or(prefs.location, |r| r.city);
    let label = if let Some(name) = report.and_then(Report::label_override) {
        name
    } else if city.key().is_some() {
        city.label(locale)
    } else {
        "—"
    };
    text(p, 360., 404., 32., 192., label, WHITE);
    if let Some(r) = report {
        let now = &r.hourly[0];
        sky::draw(p, pos2(156., 427.), 98, now.sky);
        let range = r.daily.first().map_or_else(
            || "—".to_string(),
            |today| {
                format!(
                    "{} / {}",
                    temperature(prefs, today.low),
                    temperature(prefs, today.high)
                )
            },
        );
        text(p, 360., 451., 29., 192., &range, color::variant::MUTED_COOL);
        p.text(
            pos2(564., 427.),
            Align2::CENTER_CENTER,
            temperature(prefs, now.temp),
            FontId::new(100., din()),
            WHITE,
        );
    } else {
        for x in [156., 564.] {
            text(p, x, 427., 100., 146., "- -", WHITE);
        }
        text(
            p,
            360.,
            451.,
            29.,
            192.,
            "— / —",
            color::variant::MUTED_COOL,
        );
    }
    let aqi = report.and_then(|r| r.hourly[0].aqi);
    let uv = report.and_then(|r| r.uv);
    for (x, label, value, color) in [
        (
            156.,
            "US AQI",
            aqi,
            aqi.map_or(color::variant::LINE_FORECAST, tint),
        ),
        (
            564.,
            locale.text(Key::ForecastUv),
            uv.map(u16::from),
            match uv {
                Some(0..=2) => quality::color(0x00e400),
                Some(3..=5) => color::weather::HIGH,
                None => color::variant::LINE_FORECAST,
                _ => quality::color(0xff7e00),
            },
        ),
    ] {
        text(p, x, 540., 30., 148., label, color::variant::MUTED_COOL);
        p.text(
            pos2(x, 596.),
            Align2::CENTER_CENTER,
            index_text(value),
            FontId::new(60., din()),
            WHITE,
        );
        p.rect_filled(
            Rect::from_center_size(pos2(x, 646.), vec2(146., 6.)),
            3.,
            color,
        );
    }
}

fn hours(p: &Painter, prefs: &Preferences, r: &Report, x0: f32, aqi: bool) {
    let clock = place_clock(prefs, r);
    let locale = prefs.locale;
    let highest = r
        .hourly
        .iter()
        .filter_map(|h| h.aqi)
        .max()
        .unwrap_or(0)
        .max(1);
    for (i, h) in r.hourly.iter().enumerate() {
        let x = x0 + i as f32 * WIDTH;
        if !(-WIDTH..720. + WIDTH).contains(&x) {
            continue;
        }
        let t = clock.local(h.at_s);
        let when = if i == 0 {
            locale.text(Key::TempRhNow).to_owned()
        } else {
            prefs.clock.localized_time(locale, t.hour(), t.minute())
        };
        text(p, x, 553., 28., 112., &when, color::variant::MUTED_COOL);
        if aqi {
            let Some(index) = h.aqi else {
                text(p, x, 415., 32., 108., "—", color::variant::MUTED_COOL);
                continue;
            };
            let top = 459. - 236. * f32::from(index) / f32::from(highest);
            Capsule {
                x,
                top,
                bottom: 499.,
                radius: 13.,
                corner: 13.,
            }
            .paint(p, tint(index));
            text(p, x, top - 34., 32., 108., &index.to_string(), WHITE);
        } else {
            text(p, x, 222., 36., 108., &temperature(prefs, h.temp), WHITE);
            sky::draw(p, pos2(x, 383.), 90, h.sky);
        }
    }
}

fn days(p: &Painter, prefs: &Preferences, r: &Report, x0: f32, aqi: bool) {
    let clock = place_clock(prefs, r);
    let locale = prefs.locale;
    let low = r.daily.iter().map(|d| d.low).min().unwrap_or_default();
    let high = r.daily.iter().map(|d| d.high).max().unwrap_or_default();
    let scale = |v: i16| {
        76. * (f32::from(high) - f32::from(v)) / (f32::from(high) - f32::from(low)).max(1.)
    };
    let highest = r
        .daily
        .iter()
        .filter_map(|d| d.aqi_max)
        .max()
        .unwrap_or(0)
        .max(1);
    let mut previous = None;
    for (i, d) in r.daily.iter().enumerate() {
        let x = x0 + i as f32 * WIDTH;
        if !(-WIDTH..720. + WIDTH).contains(&x) {
            continue;
        }
        let when = if i == 0 {
            locale.text(Key::Today).to_owned()
        } else {
            locale.date(clock.local(d.at_s), false)
        };
        text(p, x, 560., 28., 114., &when, color::variant::MUTED_COOL);
        if aqi {
            let (Some(min), Some(max)) = (d.aqi_min, d.aqi_max) else {
                text(p, x, 360., 32., 108., "—", color::variant::MUTED_COOL);
                continue;
            };
            let position = |v: u16| 205. * f32::from(v) / f32::from(highest);
            let top = 415. - position(max);
            let bottom = 470. - position(min);
            Capsule {
                x,
                top,
                bottom,
                radius: 14.,
                corner: 14.,
            }
            .paint(p, color::variant::LINE_FORECAST);
            p.circle_filled(pos2(x, top + 14.), 11., tint(max));
            p.circle_filled(pos2(x, bottom - 14.), 11., tint(min));
            text(p, x, top - 31., 30., 110., &max.to_string(), WHITE);
            text(p, x, bottom + 31., 30., 110., &min.to_string(), WHITE);
        } else {
            for (y, icon) in [(172., d.day), (486., d.night)] {
                if let Some(sky) = icon {
                    sky::draw(p, pos2(x, y), 68, sky);
                } else {
                    text(p, x, y, 32., 108., "—", color::variant::MUTED_COOL);
                }
            }
            let hi = pos2(x, 270. + scale(d.high));
            let lo = pos2(x, 328. + scale(d.low));
            if let Some((a, b)) = previous {
                let stroke = Stroke::new(6_f32, color::variant::LINE_FORECAST);
                p.line_segment([a, hi], stroke);
                p.line_segment([b, lo], stroke);
                p.circle_filled(a, 8., color::weather::HIGH);
                p.circle_filled(b, 8., color::weather::LOW);
            }
            previous = Some((hi, lo));
            p.circle_filled(hi, 8., color::weather::HIGH);
            p.circle_filled(lo, 8., color::weather::LOW);
            text(
                p,
                x,
                hi.y - 32.,
                30.,
                110.,
                &temperature(prefs, d.high),
                WHITE,
            );
            text(
                p,
                x,
                lo.y + 32.,
                30.,
                110.,
                &temperature(prefs, d.low),
                WHITE,
            );
        }
    }
}

fn about(p: &Painter, locale: Locale, aqi: Option<u16>) {
    text(
        p,
        360.,
        171.,
        56.,
        440.,
        &format!("US AQI  {}", index_text(aqi)),
        aqi.map_or(color::variant::MUTED_COOL, tint),
    );
    typography::BODY
        .layout(p, locale.text(Key::ForecastNote), 600., WHITE)
        .paint(p, pos2(60., 215.));
    for (i, ((_, rgb), range)) in LEVELS
        .into_iter()
        .zip(["0–50", "51–100", "101–150", "151–200", "201–300", "301+"])
        .enumerate()
    {
        let x = 60. + (i % 2) as f32 * 315.;
        let y = 421. + (i / 2) as f32 * 85.;
        p.rect_filled(
            Rect::from_min_size(pos2(x, y - 31.), vec2(285., 62.)),
            18.,
            settings::SURFACE,
        );
        p.circle_filled(pos2(x + 33., y), 11., quality::color(rgb));
        text(p, x + 158., y, 28., 205., range, WHITE);
    }
}

#[cfg(test)]
mod gpu_tests {
    use super::*;
    use crate::ui::gpu::capture;

    #[test]
    fn sample_bulletin_exercises_all_four_scrollable_charts() {
        let (mut ui, pixels) = capture();
        let mut unused = vec![[0; 4]; SIDE * SIDE];
        for daily in [false, true] {
            for aqi in [false, true] {
                ui.egui.gpu_sample_forecast(&mut ui.app, daily, aqi);
                let report = ui.egui.chart_report(&ui.app).expect("synthetic forecast");
                assert_eq!(report.hourly.len(), 24);
                assert_eq!(report.daily.len(), 15);
                assert_eq!(ui.app.forecast.daily, daily);
                assert_eq!(
                    ui.app.forecast.view,
                    if aqi { View::Aqi } else { View::Weather }
                );
                assert!(ui.app.forecast.max_scroll() > 0.);
                ui.render(&mut unused).unwrap();
                // Moving the chart on either period changes both the plot and
                // the horizontal scroll shadow while the header stays put.
                let first = pixels.borrow().clone();
                ui.app.navigation.scroll = 253.;
                ui.render(&mut unused).unwrap();
                let frame = pixels.borrow();
                assert_eq!(first[..PLOT_TOP * SIDE], frame[..PLOT_TOP * SIDE]);
                assert_ne!(
                    first[PLOT_TOP * SIDE..PLOT_BOTTOM * SIDE],
                    frame[PLOT_TOP * SIDE..PLOT_BOTTOM * SIDE]
                );
            }
        }
        assert!(ui.egui.forecast_strip.is_none());
        assert!(ui.egui.forecast_chrome.is_none());
    }

    #[test]
    fn menu_and_location_draw_visible_rows_under_the_fixed_header() {
        let (mut ui, pixels) = capture();
        let mut unused = vec![[0; 4]; SIDE * SIDE];
        ui.app.navigation.page = Page::Menu;
        ui.render(&mut unused).unwrap();
        let first = pixels.borrow().clone();
        ui.app.navigation.scroll = 153.;
        ui.render(&mut unused).unwrap();
        assert_ne!(first, *pixels.borrow());
        assert!(ui.egui.scroll_cache.is_none());

        // The real location navigation builds the catalogue and its order.
        ui.app.navigation.page = Page::Location(crate::location::View::Main);
        let point = settings::row(0).center();
        ui.app.input(touch::Pointer::Down(point.into()));
        ui.app.input(touch::Pointer::Up(point.into()));
        assert_eq!(
            ui.app.navigation.page,
            Page::Location(crate::location::View::List)
        );
        ui.render(&mut unused).unwrap();
        let first = pixels.borrow().clone();
        ui.app.editors.location.scroll = 253.;
        ui.render(&mut unused).unwrap();
        assert_ne!(first, *pixels.borrow());
        assert!(ui.egui.scroll_cache.is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_temperature_just_below_zero_has_no_minus() {
        let mut prefs = Preferences::default();
        prefs.units.fahrenheit = true;
        assert_eq!(temperature(&prefs, -18), "0°"); // -0.4 °F
        assert_eq!(temperature(&prefs, -19), "-2°");
        prefs.units.fahrenheit = false;
        assert_eq!(temperature(&prefs, 0), "0°");
        assert_eq!(temperature(&prefs, -1), "-1°");
    }
}
