//! Only a saved profile drives polling. Testing a draft never publishes its report.
use super::{Endpoint, Feed, Outcome, Outdoor, Request};
use crate::{
    app::App,
    location::Selection,
    weather_provider::{Config, Kind},
};
use std::{
    fs,
    io::ErrorKind,
    net::SocketAddrV4,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
    time::Instant,
};

struct Check {
    ticket: u64,
    config: Config,
    city: Selection,
    worker: JoinHandle<Outcome>,
}

#[derive(Default)]
pub struct Service {
    active: Config,
    city: Selection,
    lookup: Option<(u64, JoinHandle<Outcome>)>,
    directory: Option<PathBuf>,
    outdoor: Option<Outdoor>,
    // A request from a replaced profile while no feed is configured.
    orphan: Option<Request>,
    check: Option<Check>,
}

impl Service {
    /// Reuse the panel's existing Wi-Fi observations, without a separate probe.
    pub fn network_restored(&mut self) {
        if let Some(outdoor) = &mut self.outdoor {
            outdoor.feed.next = None;
            outdoor.feed.retry = super::RETRY_MIN;
            outdoor.next_poll = None;
        }
    }

    pub fn load(dir: &Path, nav: &mut App) -> Self {
        let (config, profiles) = match fs::symlink_metadata(dir.join("weather.json")) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let path = dir.join("forecast.addr");
                match fs::symlink_metadata(&path) {
                    Err(e) if e.kind() == ErrorKind::NotFound => {
                        Some((Config::initial(), Vec::new()))
                    }
                    _ => Self::legacy_config(&path).map(|c| (c, Vec::new())),
                }
            }
            _ => Config::load_all(dir).ok(),
        }
        .unwrap_or_default();
        let mut service = Self {
            directory: Some(dir.to_owned()),
            ..Self::default()
        };
        nav.editors.weather.set_profiles(profiles);
        nav.editors.weather.load(config);
        service.apply(nav);
        service
    }

    fn legacy_config(path: &Path) -> Option<Config> {
        let addr = Feed::load(path)?.endpoint.relay()?;
        Some(Config {
            kind: Kind::OpenMeteo,
            url: addr.to_string(),
            ..Config::default()
        })
    }

    pub fn legacy(path: &Path, nav: &mut App) -> Option<Self> {
        let mut service = Self::default();
        nav.editors.weather.load(Self::legacy_config(path)?);
        service.apply(nav);
        Some(service)
    }

    fn apply(&mut self, nav: &mut App) {
        let config = nav.editors.weather.current();
        self.active = config.clone();
        self.city = nav.screen.prefs.location;
        nav.editors.location.enable_online(true);
        // A detached thread could keep running and holding shared caches.
        // Let the next feed wait for it and discard its result.
        let previous = self
            .outdoor
            .take()
            .and_then(|o| o.feed.request)
            .or_else(|| self.orphan.take())
            .map(|request| Request {
                obsolete: true,
                ..request
            });
        self.outdoor = Endpoint::from_config(config, self.city).map(|endpoint| Outdoor {
            feed: Feed::with_endpoint(endpoint),
            next_poll: None,
        });
        match &mut self.outdoor {
            Some(outdoor) => outdoor.feed.request = previous,
            None => self.orphan = previous,
        }
        nav.clear_weather();
        if self.outdoor.is_none() && self.active.follows_city() {
            nav.outdoor_update(None);
        }
    }

    fn update_location(&mut self, nav: &mut crate::app::App, relay: Option<SocketAddrV4>) -> bool {
        use crate::{location::View, nav::Page, screen::Mode};
        let mut redraw = false;
        if self
            .lookup
            .as_ref()
            .is_some_and(|(_, worker)| worker.is_finished())
        {
            let (ticket, worker) = self.lookup.take().unwrap();
            let response = worker.join().ok().and_then(Result::ok);
            redraw = nav.editors.location.finish_query(ticket, response.as_ref());
        }
        if self.lookup.is_none()
            && nav.screen.mode == Mode::Active
            && nav.navigation.page == Page::Location(View::Results)
        {
            if let Some((ticket, name, language)) = nav.editors.location.take_query() {
                let deadline = Instant::now() + super::DEADLINE;
                match thread::Builder::new().name("outdoor-places".into()).spawn(
                    move || match relay {
                        Some(addr) => {
                            super::fetch(addr, deadline, &super::places_path(&name, language))
                        }
                        None => super::geocoding::search(&name, language),
                    },
                ) {
                    Ok(worker) => self.lookup = Some((ticket, worker)),
                    Err(_) => redraw |= nav.editors.location.finish_query(ticket, None),
                }
            }
        }
        redraw
    }

    pub fn update(&mut self, nav: &mut App, now: Instant) -> bool {
        let mut redraw = false;
        // The authenticated web editor can commit a tested custom profile.
        if &self.active != nav.editors.weather.current() || self.city != nav.screen.prefs.location {
            self.apply(nav);
            redraw = true;
        }
        nav.editors.location.enable_online(true);
        if self
            .orphan
            .as_ref()
            .is_some_and(|request| request.worker.is_finished())
        {
            let _ = self.orphan.take().map(|request| request.worker.join());
        }
        let relay = self.outdoor.as_ref().and_then(|o| o.feed.endpoint.relay());
        redraw |= self.update_location(nav, relay);
        let mut verified = None;
        if self
            .check
            .as_ref()
            .is_some_and(|job| job.worker.is_finished())
        {
            let job = self.check.take().unwrap();
            let response = job.worker.join().ok().and_then(Result::ok).filter(|data| {
                job.city == nav.screen.prefs.location && nav.check_weather(&job.config, data)
            });
            if nav.editors.weather.checked(job.ticket, response.is_some()) {
                verified = response;
                redraw = true;
            }
        }
        if self.check.is_none() {
            if let Some((ticket, config)) = nav.editors.weather.take_check() {
                let city = nav.screen.prefs.location;
                let utc = nav.screen.source_utc();
                let worker = Endpoint::from_config(&config, city).and_then(|endpoint| {
                    thread::Builder::new()
                        .name("weather-check".into())
                        .spawn(move || endpoint.get(city.place_id(), utc))
                        .ok()
                });
                if let Some(worker) = worker {
                    self.check = Some(Check {
                        ticket,
                        config,
                        city,
                        worker,
                    });
                } else {
                    redraw |= nav.editors.weather.checked(ticket, false);
                }
            }
        }
        if let Some(config) = nav.editors.weather.take_save() {
            // A desktop preview has no directory, so its edits live only in RAM.
            let ok = self
                .directory
                .as_ref()
                .is_none_or(|dir| config.save_all(dir, nav.editors.weather.profiles()).is_ok());
            nav.weather_saved(ok);
            if ok {
                self.apply(nav);
                // Only one-tap choices commit in the same update as their check.
                // Reuse the response after the profile has actually been saved.
                if let (Some(outdoor), Some(data)) = (&mut self.outdoor, verified) {
                    outdoor.feed.hour = nav.outdoor_key();
                    outdoor.accept(nav, now, Ok(data));
                }
            }
            redraw = true;
        }
        // An imported city is still a suggestion during first setup.
        // Explicit searches above remain available before confirmation.
        if !nav.screen.prefs.setup_pending {
            if let Some(outdoor) = &mut self.outdoor {
                redraw |= outdoor.update(nav, now);
            }
        }
        redraw
    }
}

#[cfg(test)]
mod tests;
