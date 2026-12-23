//! Fetch the same validated hourly and civil-day report as the host relay.
use super::clock::ForecastClock;
use crate::location::Selection;
use forecast_model::{Grid, AIR, WEATHER};
use serde_json::Value;
#[cfg(test)]
use {forecast_model::HOUR, serde_json::json};

fn summarize(city: Selection, issued: i64, weather: Grid, air: Option<Grid>) -> Option<Value> {
    let clock = ForecastClock::for_city(city)?;
    let next_uv = weather.uv_at(issued + forecast_model::HOUR);
    let mut report =
        forecast_model::summarize_for_display(issued, weather, air, |t| clock.local(t))?;
    report["next_uv"] = next_uv.into();
    report["source"] = "open_meteo_v1".into();
    report["city"] = clock.key().into();
    if let Some(id) = city.place_id() {
        report["source"] = "open_meteo_geo_v1".into();
        report["place_id"] = id.into();
    }
    Some(report)
}

pub(crate) fn load(
    city: Selection,
    utc: i64,
    mut fetch: impl FnMut(&str) -> Result<Value, ()>,
) -> Result<Value, ()> {
    let (lat, lon) = city.coordinates().ok_or(())?;
    let query =
        format!("latitude={lat}&longitude={lon}&timezone=GMT&timeformat=unixtime&past_days=1");
    let url = format!("https://api.open-meteo.com/v1/forecast?{query}&forecast_days=16&hourly=temperature_2m,weather_code,is_day,uv_index");
    let weather = Grid::read(fetch(&url)?, WEATHER).ok_or(())?;
    let url = format!("https://air-quality-api.open-meteo.com/v1/air-quality?{query}&forecast_days=7&hourly=us_aqi");
    let air = fetch(&url).ok().and_then(|data| Grid::read(data, AIR));
    summarize(city, utc, weather, air).ok_or(())
}

#[cfg(test)]
mod tests;
