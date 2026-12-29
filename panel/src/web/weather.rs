//! Authenticated weather source editor. Sources with a URL or an API key are
//! configured only here: a poll can commit exactly the draft tested by its
//! worker. Keyless sources go through the LCD editor's own check and save.
//! Only the LCD thread commits settings. Stored URLs and keys never leave the
//! device.
use super::{hex, random, settings::Reply};
use crate::{
    app::App,
    nav::Page,
    weather_provider::{Config, Fields, Kind},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::Path,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(super) struct Check {
    ticket: String,
    revision: String,
    profile: Config,
    city: crate::location::Selection,
    until: Instant,
    // None: a keyless source checked and saved by the LCD editor.
    worker: Option<JoinHandle<Result<Value, ()>>>,
}

impl Check {
    pub(super) fn expired(&self) -> bool {
        self.until <= Instant::now()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    revision: String,
    #[serde(default = "json_kind")]
    kind: Kind,
    url: Option<String>,
    api_key: Option<String>,
    fields: Option<Fields>,
}

fn json_kind() -> Kind {
    Kind::Json
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Poll {
    ticket: String,
}

fn revision(nav: &App) -> String {
    // Bind revisions to this server instance without exposing an API-key hash.
    let bytes = serde_json::to_vec(&(
        nav.editors.weather.current(),
        nav.editors.weather.profiles(),
    ))
    .unwrap();
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &nav.connectivity.web.weather_salt);
    hex(ring::hmac::sign(&key, &bytes).as_ref())
}

pub(super) fn sky(condition: crate::app::forecast::data::Sky) -> Option<&'static str> {
    use crate::app::forecast::data::Sky;
    match condition {
        Sky::Unknown => None,
        Sky::Sun => Some("clear_day"),
        Sky::Moon => Some("clear_night"),
        Sky::Cloud => Some("cloudy"),
        Sky::PartlyCloudy => Some("partly_cloudy_day"),
        Sky::PartlyCloudyNight => Some("partly_cloudy_night"),
        Sky::Rain => Some("rain"),
        Sky::Snow => Some("snow"),
        Sky::Sleet => Some("sleet"),
        Sky::Fog => Some("fog"),
        Sky::Haze => Some("haze"),
        Sky::Wind => Some("wind"),
    }
}

pub(super) fn forecast(nav: &App) -> Value {
    use crate::app::forecast::ForecastClock;
    let Some(report) = nav.forecast.home_report(&nav.screen) else {
        return Value::Null;
    };
    let p = nav.screen.prefs;
    let clock = ForecastClock::for_city(report.city).unwrap_or(ForecastClock::Device(p.clock));
    let temp = |n: i16| {
        p.units
            .convert(crate::Sensor::Temperature, n.into())
            .round() as i16
    };
    let hourly = report
        .hourly
        .iter()
        .map(|h| {
            let t = clock.local(h.at_s);
            json!({"time":p.clock.localized_time(p.locale,t.hour(),t.minute()),
            "temp":temp(h.temp),"sky":sky(h.sky),"aqi":h.aqi})
        })
        .collect::<Vec<_>>();
    let daily = report.daily.iter().map(|d| {
        json!({"date":p.locale.date(clock.local(d.at_s),false),"low":temp(d.low),"high":temp(d.high),
            "sky":d.day.or(d.night).and_then(sky),"aqiMin":d.aqi_min,"aqiMax":d.aqi_max})
    }).collect::<Vec<_>>();
    json!({"city":report.label_override().unwrap_or_else(||report.city.label(p.locale)),
        "uv":report.uv,"hourly":hourly,"daily":daily})
}

pub(super) fn public(nav: &App) -> Value {
    let custom = nav.editors.weather.custom();
    // Blank paths mean the panel's own forecast format.
    let fields = custom.map_or_else(
        || json!({"temperature":"","aqi":"","uv":"","sky":"","name":""}),
        |p| json!(p.fields),
    );
    // Only whether a profile exists: never its URL or key.
    let saved: Vec<Kind> = [Kind::Local, Kind::Json]
        .into_iter()
        .chain(
            crate::weather_provider::BUILTIN
                .into_iter()
                .filter(|k| k.keyed()),
        )
        .filter(|&k| nav.editors.weather.profile(k).is_some())
        .collect();
    let city = nav.screen.prefs.location;
    let city = city
        .coordinates()
        .map(|_| city.label(nav.screen.prefs.locale).to_owned());
    json!({"revision":revision(nav),"configured":custom.is_some(),
           "active":nav.editors.weather.current().kind==Kind::Json,"fields":fields,
           "kind":nav.editors.weather.current().kind,"saved":saved,"city":city})
}

// A missing URL or key reuses the stored one for the same source only.
// Both custom formats share one stored URL.
fn draft(nav: &App, edit: Edit) -> Result<Config, u16> {
    let stored = if edit.kind.custom() {
        nav.editors
            .weather
            .profile(Kind::Json)
            .or(nav.editors.weather.profile(Kind::Local))
    } else {
        nav.editors.weather.profile(edit.kind)
    };
    let mut profile = Config {
        kind: edit.kind,
        ..Default::default()
    };
    match edit.kind {
        Kind::Local | Kind::Json => {
            if edit.api_key.is_some() || (edit.kind == Kind::Local) != edit.fields.is_none() {
                return Err(422);
            }
            profile.url = edit
                .url
                .or_else(|| stored.map(|c| c.url.clone()))
                .ok_or(422u16)?;
            if let Some(fields) = edit.fields {
                profile.fields = fields;
            }
        }
        kind if kind.keyed() => {
            if edit.url.is_some() || edit.fields.is_some() {
                return Err(422);
            }
            profile.api_key = edit
                .api_key
                .or_else(|| stored.map(|c| c.api_key.clone()))
                .ok_or(422u16)?;
        }
        Kind::Off | Kind::OpenMeteoDirect | Kind::MetNorway | Kind::Wttr => {
            if edit.url.is_some() || edit.api_key.is_some() || edit.fields.is_some() {
                return Err(422);
            }
        }
        _ => return Err(422),
    }
    if !profile.valid() {
        return Err(422);
    }
    Ok(profile)
}

fn available(nav: &App) -> Result<(), u16> {
    super::panel::ready(nav)?;
    if let Page::Weather(view) = nav.navigation.page {
        use crate::settings::weather::View;
        if view != View::Kind && !(view == View::Main && nav.editors.weather.can_apply_web()) {
            return Err(409);
        }
    }
    if matches!(
        nav.navigation.page,
        Page::Location(crate::location::View::Search | crate::location::View::Results)
    ) {
        return Err(409);
    }
    Ok(())
}

pub(super) fn start(nav: &mut App, body: &[u8]) -> Reply {
    available(nav)?;
    let edit: Edit = serde_json::from_slice(body).map_err(|_| 422u16)?;
    if revision(nav) != edit.revision {
        return Err(409);
    }
    let running = nav.connectivity.web.weather.as_ref().is_some_and(|job| {
        job.worker
            .as_ref()
            .map_or(nav.editors.weather.busy(), |w| !w.is_finished())
    });
    if running || nav.editors.weather.busy() {
        return Err(503);
    }
    let revision = edit.revision.clone();
    let profile = draft(nav, edit)?;
    let city = nav.screen.prefs.location;
    if profile.follows_city() && city.coordinates().is_none() {
        return Err(424);
    }
    let ticket = hex(&random::<16>().map_err(|_| 500u16)?);
    let worker = if profile.kind.web() {
        let target = profile.target(city).ok_or(422u16)?;
        let worker = thread::Builder::new()
            .name("web-weather".into())
            .spawn(move || crate::outdoor::fetch_custom(&target))
            .map_err(|_| 503u16)?;
        Some(worker)
    } else {
        // Do not swap the source under an open LCD editor.
        if nav.navigation.page == Page::Weather(crate::settings::weather::View::Main) {
            return Err(409);
        }
        nav.editors.weather.web_choose(profile.kind);
        None
    };
    nav.connectivity.web.weather = Some(Check {
        ticket: ticket.clone(),
        revision,
        profile,
        city,
        until: Instant::now() + Duration::from_secs(30),
        worker,
    });
    Ok(json!({"ticket":ticket}))
}

pub(super) fn result(nav: &mut App, dir: &Path, body: &[u8]) -> Reply {
    let poll: Poll = serde_json::from_slice(body).map_err(|_| 422u16)?;
    let check = nav.connectivity.web.weather.as_ref().ok_or(409u16)?;
    if check.ticket != poll.ticket || check.expired() {
        return Err(409);
    }
    let Some(worker) = &check.worker else {
        let outcome = nav.editors.weather.web_outcome(check.profile.kind);
        if outcome == Ok(None) {
            return Ok(json!({"pending":true}));
        }
        nav.connectivity.web.weather = None;
        return match outcome {
            Ok(Some(true)) => Ok(json!({"pending":false,"weather":public(nav)})),
            Ok(_) => Err(422),
            Err(()) => Err(409),
        };
    };
    if !worker.is_finished() {
        return Ok(json!({"pending":true}));
    }
    // Keep the verified result while the LCD is busy. The browser can retry
    // until the ticket expires.
    available(nav)?;
    if check.revision != revision(nav)
        || (check.profile.follows_city() && check.city != nav.screen.prefs.location)
    {
        return Err(409);
    }
    let job = nav.connectivity.web.weather.take().ok_or(409u16)?;
    let worker = job.worker.ok_or(409u16)?;
    let data = worker.join().ok().and_then(Result::ok).ok_or(422u16)?;
    if !nav.check_weather(&job.profile, &data) {
        return Err(422);
    }
    job.profile
        .save_all(dir, nav.editors.weather.profiles())
        .map_err(|_| 500u16)?;
    if nav.editors.weather.current() != &job.profile {
        nav.clear_weather();
    }
    nav.editors.weather.load(job.profile);
    Ok(json!({"pending":false,"weather":public(nav)}))
}

#[cfg(test)]
mod tests;
