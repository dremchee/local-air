//! Authenticated editor for the custom JSON feed. Only the LCD thread commits
//! settings. A poll can commit exactly the draft tested by its worker.
use super::{hex, random, settings::Reply};
use crate::{
    nav::{Navigation, Page},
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
    worker: JoinHandle<Result<Value, ()>>,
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
    url: Option<String>,
    fields: Fields,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Poll {
    ticket: String,
}

fn revision(nav: &Navigation) -> String {
    // Bind revisions to this server instance without exposing an API-key hash.
    let bytes = serde_json::to_vec(&(nav.weather.current(), nav.weather.custom())).unwrap();
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &nav.web.weather_salt);
    hex(ring::hmac::sign(&key, &bytes).as_ref())
}

pub(super) fn public(nav: &Navigation) -> Value {
    let custom = nav.weather.custom();
    let fields = custom.map(|p| &p.fields).cloned().unwrap_or_default();
    json!({"revision":revision(nav),"configured":custom.is_some(),
           "active":nav.weather.current().kind==Kind::Json,"fields":fields})
}

fn available(nav: &Navigation) -> Result<(), u16> {
    super::panel::ready(nav)?;
    if let Page::Weather(view) = nav.page {
        use crate::settings::weather::View;
        if view != View::Kind && !(view == View::Main && nav.weather.can_apply_web()) {
            return Err(409);
        }
    }
    if matches!(
        nav.page,
        Page::Location(crate::location::View::Search | crate::location::View::Results)
    ) {
        return Err(409);
    }
    Ok(())
}

pub(super) fn start(nav: &mut Navigation, body: &[u8]) -> Reply {
    available(nav)?;
    let edit: Edit = serde_json::from_slice(body).map_err(|_| 422u16)?;
    if revision(nav) != edit.revision {
        return Err(409);
    }
    if nav
        .web
        .weather
        .as_ref()
        .is_some_and(|job| !job.worker.is_finished())
    {
        return Err(503);
    }
    let url = edit
        .url
        .or_else(|| nav.weather.custom().map(|c| c.url.clone()))
        .ok_or(422u16)?;
    let profile = Config {
        kind: Kind::Json,
        url,
        fields: edit.fields,
        ..Default::default()
    };
    if !profile.valid() {
        return Err(422);
    }
    let ticket = hex(&random::<16>().map_err(|_| 500u16)?);
    let city = nav.screen.prefs.location;
    let target = profile.url_for(city).ok_or(422u16)?;
    let worker = thread::Builder::new()
        .name("web-weather".into())
        .spawn(move || crate::outdoor::fetch_custom(&target))
        .map_err(|_| 503u16)?;
    nav.web.weather = Some(Check {
        ticket: ticket.clone(),
        revision: edit.revision,
        profile,
        city,
        until: Instant::now() + Duration::from_secs(30),
        worker,
    });
    Ok(json!({"ticket":ticket}))
}

pub(super) fn result(nav: &mut Navigation, dir: &Path, body: &[u8]) -> Reply {
    let poll: Poll = serde_json::from_slice(body).map_err(|_| 422u16)?;
    let check = nav.web.weather.as_ref().ok_or(409u16)?;
    if check.ticket != poll.ticket || check.expired() {
        return Err(409);
    }
    if !check.worker.is_finished() {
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
    let job = nav.web.weather.take().ok_or(409u16)?;
    let data = job.worker.join().ok().and_then(Result::ok).ok_or(422u16)?;
    if !nav.check_weather(&job.profile, &data) {
        return Err(422);
    }
    job.profile.save(dir, None).map_err(|_| 500u16)?;
    if nav.weather.current() != &job.profile {
        nav.clear_weather();
    }
    nav.weather.load(job.profile);
    Ok(json!({"pending":false,"weather":public(nav)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const POLL: &[u8] = br#"{"ticket":"valid"}"#;

    fn checked(nav: &mut Navigation, data: Value) {
        let worker = thread::spawn(move || Ok(data));
        let until = Instant::now() + Duration::from_secs(5);
        while !worker.is_finished() {
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(1));
        }
        nav.web.weather = Some(Check {
            ticket: "valid".into(),
            city: nav.screen.prefs.location,
            revision: revision(nav),
            profile: Config {
                kind: Kind::Json,
                url: "https://example.org/weather?token=secret".into(),
                ..Default::default()
            },
            until,
            worker,
        });
    }

    #[test]
    fn only_commit_valid_weather_if_the_panel_has_not_changed() {
        let mut nav = Navigation::co2();
        nav.sync_display_time(Some(1_797_411_600));
        let dir =
            std::env::temp_dir().join(format!("web-weather-{}", hex(&random::<8>().unwrap())));
        fs::create_dir(&dir).unwrap();
        nav.open_weather();
        let old = revision(&nav);
        nav.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
        checked(&mut nav, json!({"temperature": -3}));
        nav.web.weather.as_mut().unwrap().profile.url = "https://example.org/{lat}/{lon}".into();
        nav.screen.prefs.location = crate::location::Selection::from_key("America/New_York");
        assert_eq!(result(&mut nav, &dir, POLL), Err(409));
        assert!(!dir.join("weather.json").exists());
        checked(&mut nav, json!({"temperature": -3}));
        assert_eq!(result(&mut nav, &dir, br#"{"ticket":"other"}"#), Err(409));
        nav.weather.load(Config {
            kind: Kind::Wttr,
            query: "Ryazan".into(),
            ..Default::default()
        });
        assert_eq!(result(&mut nav, &dir, POLL), Err(409));
        let body = json!({"revision": old, "fields": Fields::default()});
        assert_eq!(start(&mut nav, body.to_string().as_bytes()), Err(409));
        checked(&mut nav, json!({"wrong_field":-3}));
        assert_eq!(result(&mut nav, &dir, POLL), Err(422));
        assert_eq!(nav.weather.current().kind, Kind::Wttr);
        assert!(!dir.join("weather.json").exists());

        checked(&mut nav, json!({"temperature": -3}));
        let page = nav.page;
        nav.page = Page::Location(crate::location::View::Search);
        assert_eq!(result(&mut nav, &dir, POLL), Err(409));
        assert!(nav.web.weather.is_some());
        nav.page = page;
        let reply = result(&mut nav, &dir, POLL).unwrap();
        assert_eq!(reply["weather"]["active"], true);
        assert!(!reply.to_string().contains("secret"));
        assert!(Config::load(&dir).unwrap().0 == *nav.weather.current());
        assert!(nav.weather.current().url.ends_with("token=secret"));
        assert_eq!(result(&mut nav, &dir, POLL), Err(409));
        fs::remove_dir_all(dir).unwrap();
    }
}
