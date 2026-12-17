use super::{data::Report, *};
use crate::weather_provider::Kind;
use crate::{datetime::Clock, locale::Locale, screen::Preferences};
use egui::Stroke;

const WHITE: Color32 = Color32::WHITE;
const GREY: Color32 = Color32::from_rgb(161, 163, 177);
const LINE: Color32 = Color32::from_rgb(60, 62, 79);
const HIGH: Color32 = Color32::from_rgb(255, 196, 74);
const LOW: Color32 = Color32::from_rgb(99, 198, 255);

fn text(p: &Painter, x: f32, y: f32, size: f32, width: f32, s: &str, c: Color32) {
    let font = widgets::fit_font(p, s, size, width);
    let galley = p.layout_no_wrap(s.to_owned(), font, c);
    let start = pos2(x, y) - galley.size() * 0.5;
    // Keep an edge icon visible as a scroll cue, but never let clipping
    // change a temperature such as -10° into a reading of 0°.
    if start.x >= 0. && start.x + galley.size().x <= SIDE as f32 {
        p.galley(start, galley, c);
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
    format!("{:.0}°", prefs.units.convert(4, n.into()))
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
    pub(in crate::ui) fn draw_sky(&self, p: &Painter, center: Pos2, size: f32) {
        sky::draw(p, center, size, self.sky);
    }
}

impl Egui {
    pub(in crate::ui) fn outside(&self) -> Option<Outside> {
        let panel = &self.nav.forecast;
        let prefs = &self.nav.screen.prefs;
        if !panel.live() {
            return None;
        }
        let r = panel.home_report(&self.nav.screen)?;
        let current = &r.hourly[0];
        Some(Outside {
            sky: current.sky,
            city: r
                .label_override()
                .unwrap_or_else(|| r.city.label(prefs.locale))
                .to_owned(),
            temp: temperature(prefs, current.temp),
            aqi: current.aqi,
            color: current.aqi.map_or(quality::INACTIVE, tint),
        })
    }

    pub(in crate::ui) fn home_summary(&self, p: &Painter) {
        let panel = &self.nav.forecast;
        let screen = &self.nav.screen;
        let prefs = &screen.prefs;
        // The instrument's clock follows display settings even when the
        // selected forecast city is in another time zone.
        let at = self.display_time();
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
                LOW,
            );
        } else if report.is_some() && panel.live() {
            self.weather_credit(p, 360., 573.);
        }
    }

    fn weather_credit(&self, p: &Painter, x: f32, y: f32) {
        let key = match self.nav.weather.current().kind {
            Kind::Local => Key::WeatherLocal,
            Kind::Json => Key::WeatherJson,
            Kind::WeatherApi => return text(p, x, y + 15., 23., 194., "WeatherAPI.com", LOW),
            Kind::Wttr => return text(p, x, y + 15., 23., 178., "wttr.in", LOW),
            Kind::MetNorway => {
                text(p, x, y, 23., 178., "MET Norway", LOW);
                return text(p, x, y + 30., 18., 178., "CC BY 4.0", GREY);
            }
            // Text credit per the OpenWeather guide: no logo, so no brand licence is needed.
            Kind::OpenWeather => {
                text(p, x, y, 18., 210., "Weather data © OpenWeather", WHITE);
                text(p, x, y + 24., 15., 210., "openweathermap.org", LOW);
                return text(p, x, y + 44., 15., 210., "ODbL", GREY);
            }
            _ => {
                text(p, x, y, 23., 178., "Open-Meteo", LOW);
                text(p, x, y + 31., 18., 180., "CAMS ENSEMBLE", GREY);
                return;
            }
        };
        text(
            p,
            x,
            y + 15.,
            23.,
            178.,
            self.nav.screen.prefs.locale.text(key),
            LOW,
        );
    }

    pub(in crate::ui) fn forecast_page(&self, p: &Painter) -> bool {
        if self.nav.page != Page::Forecast {
            return false;
        }
        let panel = &self.nav.forecast;
        let prefs = &self.nav.screen.prefs;
        let locale = prefs.locale;
        self.image(p, "back", 30., 30.);
        let title = locale.text(match panel.view {
            View::Summary => Key::ForecastOutdoor,
            View::Weather => Key::ForecastWeather,
            View::Aqi | View::About => Key::ForecastAqi,
        });
        widgets::fit_label(
            p,
            130.,
            60.,
            Align2::LEFT_CENTER,
            title,
            WHITE,
            if panel.live() { 288. } else { 335. },
        );
        if !panel.available() {
            text(
                p,
                360.,
                360.,
                32.,
                640.,
                locale.text(Key::ForecastNotConfigured),
                GREY,
            );
            return true;
        }
        if panel.live() {
            self.weather_credit(p, 518., 46.);
        } else {
            p.rect_filled(
                Rect::from_center_size(pos2(534., 60.), vec2(128., 46.)),
                23.,
                settings::TILE,
            );
            text(p, 534., 60., 24., 109., locale.text(Key::ForecastDemo), LOW);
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
                text(p, 360., 360., 32., 640., locale.text(key), GREY);
                return true;
            }
        };
        match panel.view {
            View::Summary => {
                let at = place_clock(prefs, report).local(report.clock_s);
                summary(p, prefs, Some(report), Some(at), 146.);
            }
            View::About => about(p, locale, report.hourly[0].aqi),
            View::Weather | View::Aqi if report.daily.is_empty() => {
                text(
                    p,
                    360.,
                    360.,
                    32.,
                    620.,
                    locale.text(Key::WeatherCurrentOnly),
                    GREY,
                );
                // WeatherAPI.com terms require this notice wherever its data is shown.
                if self.nav.weather.current().kind == Kind::WeatherApi {
                    let g = p.layout(
                        locale.text(Key::WeatherApiDisclaimer).into(),
                        FontId::proportional(22.),
                        GREY,
                        600.,
                    );
                    p.galley(pos2(60., 420.), g, GREY);
                }
            }
            View::Weather | View::Aqi => {
                if panel.view == View::Aqi {
                    p.circle_filled(pos2(665., 60.), 20., WHITE);
                    p.circle_filled(pos2(665., 60.), 17., Color32::from_rgb(15, 17, 37));
                    text(p, 665., 60., 28., 26., "i", WHITE);
                }
                let x0 = MARGIN + WIDTH / 2. - self.nav.scroll.round();
                let plot = p.with_clip_rect(Rect::from_min_max(pos2(0., 120.), pos2(720., 610.)));
                if panel.daily {
                    days(&plot, prefs, report, x0, panel.view == View::Aqi);
                } else {
                    hours(&plot, prefs, report, x0, panel.view == View::Aqi);
                }
                self.segments(p, Segments::Forecast, panel.daily, 0.);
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
    text(p, 360., date_y, 30., 560., &date, GREY);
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
            GREY,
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
        sky::draw(p, pos2(156., 427.), 98., now.sky);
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
        text(p, 360., 451., 29., 192., &range, GREY);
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
        text(p, 360., 451., 29., 192., "— / —", GREY);
    }
    let aqi = report.and_then(|r| r.hourly[0].aqi);
    let uv = report.and_then(|r| r.uv);
    for (x, label, value, color) in [
        (156., "US AQI", aqi, aqi.map_or(LINE, tint)),
        (
            564.,
            locale.text(Key::ForecastUv),
            uv.map(u16::from),
            match uv {
                Some(0..=2) => quality::color(0x00e400),
                Some(3..=5) => HIGH,
                None => LINE,
                _ => quality::color(0xff7e00),
            },
        ),
    ] {
        text(p, x, 540., 30., 148., label, GREY);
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
        text(p, x, 553., 28., 112., &when, GREY);
        if aqi {
            let Some(index) = h.aqi else {
                text(p, x, 415., 32., 108., "—", GREY);
                continue;
            };
            let top = 459. - 236. * f32::from(index) / f32::from(highest);
            p.rect_filled(
                Rect::from_min_max(pos2(x - 13., top), pos2(x + 13., 499.)),
                13.,
                tint(index),
            );
            text(p, x, top - 34., 32., 108., &index.to_string(), WHITE);
        } else {
            text(p, x, 222., 36., 108., &temperature(prefs, h.temp), WHITE);
            sky::draw(p, pos2(x, 383.), 90., h.sky);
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
        text(p, x, 560., 28., 114., &when, GREY);
        if aqi {
            let (Some(min), Some(max)) = (d.aqi_min, d.aqi_max) else {
                text(p, x, 360., 32., 108., "—", GREY);
                continue;
            };
            let position = |v: u16| 205. * f32::from(v) / f32::from(highest);
            let top = 415. - position(max);
            let bottom = 470. - position(min);
            p.rect_filled(
                Rect::from_min_max(pos2(x - 14., top), pos2(x + 14., bottom)),
                14.,
                LINE,
            );
            p.circle_filled(pos2(x, top + 14.), 11., tint(max));
            p.circle_filled(pos2(x, bottom - 14.), 11., tint(min));
            text(p, x, top - 31., 30., 110., &max.to_string(), WHITE);
            text(p, x, bottom + 31., 30., 110., &min.to_string(), WHITE);
        } else {
            for (y, icon) in [(172., d.day), (486., d.night)] {
                if let Some(sky) = icon {
                    sky::draw(p, pos2(x, y), 68., sky);
                } else {
                    text(p, x, y, 32., 108., "—", GREY);
                }
            }
            let hi = pos2(x, 270. + scale(d.high));
            let lo = pos2(x, 328. + scale(d.low));
            if let Some((a, b)) = previous {
                let stroke = Stroke::new(6_f32, LINE);
                p.line_segment([a, hi], stroke);
                p.line_segment([b, lo], stroke);
                p.circle_filled(a, 8., HIGH);
                p.circle_filled(b, 8., LOW);
            }
            previous = Some((hi, lo));
            p.circle_filled(hi, 8., HIGH);
            p.circle_filled(lo, 8., LOW);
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
        aqi.map_or(GREY, tint),
    );
    let g = p.layout(
        locale.text(Key::ForecastNote).into(),
        FontId::proportional(27.),
        WHITE,
        600.,
    );
    p.galley(pos2(60., 231.), g, WHITE);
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
            settings::TILE,
        );
        p.circle_filled(pos2(x + 33., y), 11., quality::color(rgb));
        text(p, x + 158., y, 28., 205., range, WHITE);
    }
}
