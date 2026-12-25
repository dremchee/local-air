//! Outdoor US AQI from the bulletin, independent of the indoor PM2.5 standard.
use super::{
    data::{Hour, Report},
    *,
};
use crate::{
    screen::Preferences,
    sensor::Grade,
    ui::reading_scale::{ReadingScale, LEFT, RIGHT},
};

// The same inclusive thresholds drive the home screen, charts and help.
// https://www.airnow.gov/aqi/aqi-basics/
const LEVELS: [Grade; 6] = [
    (50., 0x00e400, Key::Good),
    (100., 0xffd600, Key::Moderate),
    (150., 0xff7e00, Key::AqiSensitive),
    (200., 0xff3030, Key::Unhealthy),
    (300., 0xcc0065, Key::VeryUnhealthy),
    (f64::INFINITY, 0x9c183a, Key::Hazardous),
];

fn level(aqi: u16) -> usize {
    LEVELS.partition_point(|b| b.0 < f64::from(aqi))
}

pub(super) fn tint(aqi: u16) -> Color32 {
    quality::color(LEVELS[level(aqi)].1)
}

fn status(i: usize) -> Key {
    if LEVELS[i].2 == Key::AqiSensitive {
        Key::AqiSensitiveStatus
    } else {
        LEVELS[i].2
    }
}

// Prefer the first change of category. With a steady outlook, show the
// nearest available forecast. Never substitute a future AQI for "now".
fn outlook(hours: &[Hour]) -> Option<(i64, u16)> {
    let (now, rest) = hours.split_first()?;
    let current = now.aqi.map(level);
    let mut available = rest.iter().filter_map(|h| Some((h.at_s, h.aqi?)));
    let first = available.clone().next();
    available
        .find(|&(_, v)| Some(level(v)) != current)
        .or(first)
}

fn forecast_line(prefs: &Preferences, hours: &[Hour], clock: ForecastClock) -> String {
    let locale = prefs.locale;
    let Some((at, index)) = outlook(hours) else {
        return locale.text(Key::ForecastError).to_owned();
    };
    let time = clock.local(at);
    let mut when = prefs
        .clock
        .localized_time(locale, time.hour(), time.minute());
    if time.date() != clock.local(hours[0].at_s).date() {
        when = format!("{} {}", locale.date(time, false), when);
    }
    let label = locale.text(Key::AqiForecastAt).replace("{time}", &when);
    format!(
        "{label}   ·   {index}   ·   {}",
        locale.text(status(level(index)))
    )
}

pub(super) fn about(p: &Painter, prefs: &Preferences, report: &Report, clock: ForecastClock) {
    let locale = prefs.locale;
    let current = report.hourly.first().and_then(|h| h.aqi);
    let grade = current.map(level);
    let color = match grade.map(|i| LEVELS[i]) {
        // Keep the dark end of the scale legible on the panel background.
        Some((_, _, Key::VeryUnhealthy)) => quality::color(0xff529e),
        Some((_, _, Key::Hazardous)) => quality::color(0xff708d),
        Some((_, rgb, _)) => quality::color(rgb),
        None => settings::MUTED,
    };
    ReadingScale {
        number: current.map_or_else(|| "--".into(), |v| v.to_string()),
        unit: "US AQI",
        value: current.map(f64::from),
        color,
        level: grade.map_or(Key::NoData, status),
        bands: &LEVELS,
    }
    .paint(p, locale, 0., |limit| limit.to_string());

    let advice: [Key; LEVELS.len()] = [
        Key::AqiGood,
        Key::AqiModerate,
        Key::AqiRisk,
        Key::AqiUnhealthy,
        Key::AqiVeryUnhealthy,
        Key::AqiHazardous,
    ];
    let row = |y, s: &str| {
        p.text(
            pos2(LEFT, y),
            Align2::LEFT_CENTER,
            s,
            widgets::fit_font(p, s, 26., RIGHT - LEFT),
            Color32::WHITE,
        );
    };
    row(493., locale.text(grade.map_or(Key::NoData, |i| advice[i])));
    row(533., &forecast_line(prefs, &report.hourly, clock));
    let note = locale.text(Key::ForecastNote);
    let style = air_ui::text::Style {
        size: 26.,
        leading: 40.,
    };
    let mut block = style.layout(p, note, RIGHT - LEFT, settings::MUTED);
    if block.height > 120. {
        block = typography::NOTE.layout(p, note, RIGHT - LEFT, settings::MUTED);
    }
    debug_assert!(block.height <= 144., "{locale:?} AQI note");
    block.paint(p, pos2(LEFT, 562.));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{locale::Locale, touch::Pointer};

    #[test]
    fn exact_limits_keep_the_lower_category() {
        for (i, end) in [50, 100, 150, 200, 300].into_iter().enumerate() {
            assert_eq!(level(end), i);
            assert_eq!(level(end + 1), i + 1);
            assert_ne!(tint(end), tint(end + 1));
        }
        assert_eq!(status(level(0)), Key::Good);
        assert_eq!(status(level(101)), Key::AqiSensitiveStatus);
        assert_eq!(status(level(500)), Key::Hazardous);
    }

    fn hours(values: &[Option<u16>]) -> Vec<Hour> {
        values
            .iter()
            .enumerate()
            .map(|(i, &aqi)| Hour {
                at_s: 1_797_411_600 + i as i64 * 3600,
                sky: data::Sky::Sun,
                temp: 0,
                aqi,
            })
            .collect()
    }

    #[test]
    fn outlook_prefers_a_change_and_skips_missing_samples() {
        let mut h = hours(&[Some(43), None, Some(48), Some(56)]);
        assert_eq!(outlook(&h), Some((h[3].at_s, 56)));
        assert_eq!(outlook(&h[..3]), Some((h[2].at_s, 48)));
        assert_eq!(outlook(&h[..2]), None);
        h[0].aqi = None;
        h[2].aqi = Some(0);
        assert_eq!(outlook(&h), Some((h[2].at_s, 0)));
        assert_eq!(outlook(&[]), None);
    }

    #[test]
    fn forecast_uses_the_city_clock_and_marks_a_new_day() {
        let mut prefs = Preferences::default();
        prefs.locale = Locale::Ru;
        prefs.clock.h24 = true;
        let city = crate::location::Selection::from_key("Europe/Moscow");
        let clock = || ForecastClock::for_city(city).unwrap();
        let mut h = hours(&[Some(43), Some(48), Some(56)]);
        assert_eq!(
            forecast_line(&prefs, &h, clock()),
            "Прогноз на 14:00   ·   56   ·   Умеренно"
        );
        for hour in &mut h {
            hour.at_s += 10 * 3600;
        }
        assert!(forecast_line(&prefs, &h, clock()).contains("17.12 00:00"));
        prefs.clock.h24 = false;
        assert!(forecast_line(&prefs, &h, clock()).contains("12:00 AM"));
    }

    #[test]
    fn scale_renders_in_each_language_and_marks_only_current_data() {
        let mut ui = Preview::new().unwrap();
        ui.app
            .observe(&crate::app::forecast::tests::state())
            .unwrap();
        ui.app.open_forecast_chart(true, false);
        for down in [true, false] {
            ui.app.input(Pointer::button(660., 60., down));
        }
        assert_eq!(ui.app.forecast.view, View::About);
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        for locale in Locale::ALL {
            ui.app.screen.prefs.locale = locale;
            ui.app.screen.prefs.units.china = true;
            let Some(State::Ready(r)) = &mut ui.app.forecast.state else {
                panic!()
            };
            r.hourly[0].aqi = Some(101);
            ui.render(&mut pixels).unwrap();
            assert_ne!(pixels[372 * SIDE + 256], pixels[0]);
        }
        for (value, x) in [(Some(50), Some(139)), (Some(51), Some(147)), (None, None)] {
            let Some(State::Ready(r)) = &mut ui.app.forecast.state else {
                panic!()
            };
            r.hourly[0].aqi = value;
            ui.render(&mut pixels).unwrap();
            let marker = &pixels[372 * SIDE..373 * SIDE];
            match x {
                Some(x) => assert_ne!(marker[x], pixels[0]),
                None => assert!(marker.iter().all(|pixel| *pixel == pixels[0])),
            }
        }
    }
}
