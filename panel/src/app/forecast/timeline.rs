//! Direct forecasts. All three endpoints return Celsius, Unix times (MET uses
//! RFC 3339), and no guaranteed US AQI. Keep their original time axes.
use super::{
    clock::ForecastClock,
    data::{Day, Hour, Report, Sky},
    named::met_sky,
};
use crate::{location::Selection, weather_provider::Kind};
use forecast_model::HOUR;
use serde_json::Value;
use time::Date;

fn temperature(v: &Value) -> Option<i16> {
    let n = v.as_f64()?;
    (-100.0..=70.0).contains(&n).then(|| n.round() as i16)
}

fn uv(v: &Value) -> Option<u8> {
    let n = v.as_f64()?;
    (0.0..=30.0).contains(&n).then(|| n.round() as u8)
}

// Visual Crossing's default icon set and Pirate Weather's Dark Sky names.
fn icon(v: &Value) -> Option<Sky> {
    Some(match v.as_str()? {
        "clear-day" => Sky::Sun,
        "clear-night" => Sky::Moon,
        "partly-cloudy-day" => Sky::PartlyCloudy,
        "partly-cloudy-night" => Sky::PartlyCloudyNight,
        "cloudy" => Sky::Cloud,
        "fog" => Sky::Fog,
        "wind" => Sky::Wind,
        "haze" | "smoke" | "dust" => Sky::Haze,
        "sleet" => Sky::Sleet,
        "snow" | "hail" | "snow-showers-day" | "snow-showers-night" => Sky::Snow,
        "rain"
        | "thunderstorm"
        | "showers-day"
        | "showers-night"
        | "thunder-rain"
        | "thunder-showers-day"
        | "thunder-showers-night" => Sky::Rain,
        _ => Sky::Unknown,
    })
}

struct Timeline {
    clock: ForecastClock,
    today: Date,
    report: Report,
}

impl Timeline {
    // Derive noon for each date independently, including 23/25-hour days.
    fn noon(&self, date: Date) -> Option<i64> {
        let utc = date.with_hms(12, 0, 0).ok()?.assume_utc().unix_timestamp();
        let correct = |t| utc - i64::from(self.clock.local(t).offset().whole_seconds());
        let noon = correct(correct(utc));
        let local = self.clock.local(noon);
        (local.date() == date && local.to_hms() == (12, 0, 0)).then_some(noon)
    }

    fn hour(&mut self, time: i64, temp: i16, sky: Sky, uv: Option<u8>) -> Option<()> {
        let r = &mut self.report;
        if time <= r.issued_s - HOUR || r.hourly.len() == 24 {
            return Some(());
        }
        if let Some(last) = r.hourly.last() {
            if time != last.at_s + HOUR {
                return None;
            }
        } else if time > r.issued_s {
            return None;
        }
        match r.hourly.len() {
            0 => r.uv = uv,
            1 => r.next_uv = uv,
            _ => {}
        }
        r.hourly.push(Hour {
            at_s: time,
            temp,
            sky,
            aqi: None,
        });
        Some(())
    }

    fn day(&mut self, date: Date, low: i16, high: i16) -> Option<&mut Day> {
        if low > high
            || date.to_julian_day() - self.today.to_julian_day() != self.report.daily.len() as i32
        {
            return None;
        }
        let at_s = self.noon(date)?;
        self.report.daily.push(Day {
            at_s,
            low,
            high,
            day: None,
            night: None,
            aqi_min: None,
            aqi_max: None,
        });
        self.report.daily.last_mut()
    }

    fn met(&mut self, data: &Value) -> Option<()> {
        let rows = data["properties"]["timeseries"].as_array()?;
        let mut previous = None;
        for row in rows {
            let at = row["time"]
                .as_str()?
                .parse::<jiff::Timestamp>()
                .ok()?
                .as_second();
            if at % HOUR != 0 || previous.is_some_and(|t| t >= at) {
                return None;
            }
            previous = Some(at);
            let local = self.clock.local(at);
            let date = local.date();
            if at <= self.report.issued_s - HOUR && date < self.today {
                continue;
            }
            let data = &row["data"];
            let temp = temperature(&data["instant"]["details"]["air_temperature"])?;
            let hourly = &data["next_1_hours"]["summary"]["symbol_code"];
            let symbol = hourly
                .as_str()
                .or_else(|| data["next_6_hours"]["summary"]["symbol_code"].as_str());
            let Some(code) = symbol else {
                // The final instant has no forecast period following it.
                break;
            };
            let sky = met_sky(code);
            if hourly.is_string() {
                self.hour(at, temp, sky, None)?;
            } else if self.report.hourly.len() < 24 {
                return None;
            }
            if date < self.today {
                continue;
            }
            let index = (date.to_julian_day() - self.today.to_julian_day()) as usize;
            if index >= 10 {
                break;
            }
            if index == self.report.daily.len() {
                self.day(date, temp, temp)?;
            }
            let day = self.report.daily.get_mut(index)?;
            day.low = day.low.min(temp);
            day.high = day.high.max(temp);
            let night = match code.split_once('_') {
                Some((_, period)) => period != "day",
                None => !(6..18).contains(&local.hour()),
            };
            let slot = if night { &mut day.night } else { &mut day.day };
            let priority = |s| match s {
                Sky::Snow | Sky::Sleet => 4,
                Sky::Rain => 3,
                Sky::Cloud | Sky::Fog | Sky::Haze | Sky::Wind => 2,
                Sky::PartlyCloudy | Sky::PartlyCloudyNight => 1,
                _ => 0,
            };
            if slot.is_none_or(|old| priority(sky) > priority(old)) {
                *slot = Some(sky);
            }
        }
        Some(())
    }

    fn provider_hours(&mut self, rows: &Value, time: &str, temp: &str, uv_key: &str) -> Option<()> {
        for h in rows.as_array()? {
            let at = h[time].as_i64()?;
            let local = self.clock.local(at);
            // The daily blocks have a single icon. Use a real local midnight
            // observation for the second icon only when the feed provides one.
            if local.hour() == 0 {
                let index = local.date().to_julian_day() - self.today.to_julian_day();
                if let Some(d) = self.report.daily.get_mut(index as usize) {
                    d.night = icon(&h["icon"]);
                }
            }
            if self.report.hourly.len() < 24 && at > self.report.issued_s - HOUR {
                self.hour(
                    at,
                    temperature(&h[temp])?,
                    icon(&h["icon"])?,
                    uv(&h[uv_key]),
                )?;
            }
        }
        Some(())
    }

    fn keyed(&mut self, kind: Kind, data: &Value) -> Option<()> {
        let visual = kind == Kind::VisualCrossing;
        let (time, low, high, days) = if visual {
            ("datetimeEpoch", "tempmin", "tempmax", &data["days"])
        } else {
            (
                "time",
                "temperatureMin",
                "temperatureMax",
                &data["daily"]["data"],
            )
        };
        for row in days.as_array()?.iter().take(15) {
            let at = row[time].as_i64()?;
            let date = self.clock.local(at).date();
            if date < self.today {
                continue;
            }
            let daily = self.day(date, temperature(&row[low])?, temperature(&row[high])?)?;
            daily.day = Some(match icon(&row["icon"])? {
                Sky::Moon => Sky::Sun,
                Sky::PartlyCloudyNight => Sky::PartlyCloudy,
                sky => sky,
            });
            if visual {
                self.provider_hours(&row["hours"], time, "temp", "uvindex")?;
            }
        }
        if !visual {
            self.provider_hours(&data["hourly"]["data"], time, "temperature", "uvIndex")?;
        }
        Some(())
    }
}

pub(super) fn parse(kind: Kind, city: Selection, now: i64, data: &Value) -> Option<Report> {
    let clock = ForecastClock::for_city(city)?;
    let mut timeline = Timeline {
        today: clock.local(now).date(),
        clock,
        report: Report {
            city,
            place_name: None,
            issued_s: now,
            clock_s: now,
            hourly: Vec::with_capacity(24),
            daily: Vec::new(),
            uv: None,
            next_uv: None,
        },
    };
    match kind {
        Kind::MetNorway => timeline.met(data)?,
        Kind::PirateWeather | Kind::VisualCrossing => timeline.keyed(kind, data)?,
        _ => return None,
    }
    let report = timeline.report;
    (report.hourly.len() == 24 && !report.daily.is_empty()).then_some(report)
}

#[cfg(test)]
mod tests;
