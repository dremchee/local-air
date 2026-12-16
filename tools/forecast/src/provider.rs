use crate::{smoke, Place};
use anyhow::{ensure, Context, Result};
use forecast_model::{Grid, AIR, WEATHER};
use serde_json::{json, Value};
use std::{
    io::Read,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
pub fn label(s: &str) -> bool {
    let hidden = |c: char| {
        c.is_control()
            || (c.is_whitespace() && c != ' ')
            || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' |
            '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    s.chars().count() <= 48
        && s.trim() == s
        && s.chars().any(char::is_alphabetic)
        && !s.chars().any(hidden)
}
pub enum Source {
    Live(ureq::Agent),
    Fixture,
    #[cfg(test)]
    Mock(fn(&str) -> Result<Value>),
}
impl Source {
    pub fn live() -> Self {
        Self::Live(
            ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(5)))
                .max_redirects(0)
                .build()
                .new_agent(),
        )
    }
    fn json(&self, url: &str, limit: u64) -> Result<Value> {
        #[cfg(test)]
        if let Self::Mock(reply) = self {
            return reply(url);
        }
        let Self::Live(agent) = self else {
            return smoke::geocode(url);
        };
        let mut res = agent.get(url).call()?;
        let mut bytes = Vec::new();
        res.body_mut()
            .with_config()
            .limit(limit + 1)
            .reader()
            .take(limit + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= limit as usize, "oversized upstream response");
        Ok(serde_json::from_slice(&bytes)?)
    }
    fn grid(&self, p: &Place, air: bool, t: i64) -> Result<Grid> {
        let (endpoint, days, fields) = if air {
            ("air-quality-api.open-meteo.com/v1/air-quality", 7, AIR)
        } else {
            ("api.open-meteo.com/v1/forecast", 16, WEATHER)
        };
        let data = if matches!(self, Self::Fixture) {
            smoke::grid(p, air, t)
        } else {
            let keys = fields.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(",");
            self.json(&format!("https://{endpoint}?latitude={}&longitude={}&hourly={keys}&timezone=GMT&timeformat=unixtime&past_days=1&forecast_days={days}",p.lat,p.lon),128*1024)?
        };
        ensure!(data["hourly_units"]
            .as_object()
            .is_some_and(|v| v.len() == fields.len() + 1));
        Grid::read(data, fields).context("invalid hourly data")
    }
    pub fn forecast(&self, p: &Place, id: Option<u32>) -> Value {
        let start = now();
        let weather = self.grid(p, false, start);
        let air = weather
            .as_ref()
            .ok()
            .and_then(|_| self.grid(p, true, start).ok());
        let t = now();
        let mut report = match weather {
            Ok(g) => forecast_model::summarize(t, g, air, |s| p.local(s))
                .unwrap_or_else(|| json!({"status":"error"})),
            Err(e) if e.is::<ureq::Error>() || e.is::<std::io::Error>() => {
                json!({"status":"offline"})
            }
            Err(_) => json!({"status":"error"}),
        };
        let source = if let Some(id) = id {
            report["place_id"] = id.into();
            "open_meteo_geo_v1"
        } else if let Some(n) = &p.name {
            report["place_name"] = json!(n);
            "open_meteo_place_v1"
        } else {
            "open_meteo_v1"
        };
        report["city"] = json!(p.key);
        report["source"] = source.into();
        report["issued_s"] = t.into();
        report
    }
    fn geocode(&self, action: &str) -> Result<Value> {
        let v = self.json(
            &format!("https://geocoding-api.open-meteo.com/v1/{action}"),
            65536,
        )?;
        ensure!(
            v.is_object() && (v["error"].is_null() || v["error"] == false),
            "geocoding failed"
        );
        Ok(v)
    }
    pub fn by_id(&self, id: u32) -> Result<Place> {
        let row = self.geocode(&format!("get?id={id}"))?;
        ensure!(row["id"] == id, "unexpected place ID");
        from_row(&row)
    }
    pub fn search(&self, name: &str, language: &str) -> Result<Value> {
        let mut encoded = String::new();
        for b in name.bytes() {
            use std::fmt::Write;
            write!(encoded, "%{b:02X}")?;
        }
        let response = self.geocode(&format!(
            "search?name={encoded}&language={language}&count=10"
        ))?;
        places(&response)
    }
}
fn from_row(row: &Value) -> Result<Place> {
    ensure!(
        row["id"]
            .as_u64()
            .is_some_and(|id| id > 0 && id <= u32::MAX as u64)
            && row["name"].as_str().is_some_and(label),
        "invalid place"
    );
    Place::new(
        row["timezone"].as_str().context("time zone")?,
        row["latitude"].as_f64().context("latitude")?,
        row["longitude"].as_f64().context("longitude")?,
        None,
    )
}
pub fn places(data: &Value) -> Result<Value> {
    let mut places = vec![];
    if let Some(results) = data.get("results") {
        for row in results
            .as_array()
            .context("invalid results")?
            .iter()
            .take(10)
        {
            let Ok(place) = from_row(row) else { continue };
            let Some(country) = row["country_code"]
                .as_str()
                .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()))
            else {
                continue;
            };
            let region = row["admin1"].as_str().filter(|s| label(s)).unwrap_or("");
            places.push(json!({"id":row["id"],"zone":place.key,"name":row["name"],"latitude":place.lat,"longitude":place.lon,"country":country,"region":region}));
        }
    }
    Ok(json!({"places":places}))
}
