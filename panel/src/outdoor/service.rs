//! Only a saved profile drives polling. Testing a draft never publishes its report.
use super::{Endpoint, Feed, Outcome, Outdoor, Request};
use crate::{
    location::Selection,
    nav::Navigation,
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

    pub fn load(dir: &Path, nav: &mut Navigation) -> Self {
        let (config, custom) = match fs::symlink_metadata(dir.join("weather.json")) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let path = dir.join("forecast.addr");
                match fs::symlink_metadata(&path) {
                    Err(e) if e.kind() == ErrorKind::NotFound => Some((Config::initial(), None)),
                    _ => Self::legacy_config(&path).map(|c| (c, None)),
                }
            }
            _ => Config::load(dir).ok(),
        }
        .unwrap_or_default();
        let mut service = Self {
            directory: Some(dir.to_owned()),
            ..Self::default()
        };
        nav.weather.set_custom(custom);
        nav.weather.load(config);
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

    pub fn legacy(path: &Path, nav: &mut Navigation) -> Option<Self> {
        let mut service = Self::default();
        nav.weather.load(Self::legacy_config(path)?);
        service.apply(nav);
        Some(service)
    }

    fn apply(&mut self, nav: &mut Navigation) {
        let config = nav.weather.current();
        self.active = config.clone();
        self.city = nav.screen.prefs.location;
        nav.location.enable_online(true);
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

    fn update_location(
        &mut self,
        nav: &mut crate::nav::Navigation,
        relay: Option<SocketAddrV4>,
    ) -> bool {
        use crate::{location::View, nav::Page, screen::Mode};
        let mut redraw = false;
        if self
            .lookup
            .as_ref()
            .is_some_and(|(_, worker)| worker.is_finished())
        {
            let (ticket, worker) = self.lookup.take().unwrap();
            let response = worker.join().ok().and_then(Result::ok);
            redraw = nav.location.finish_query(ticket, response.as_ref());
        }
        if self.lookup.is_none()
            && nav.screen.mode == Mode::Active
            && nav.page == Page::Location(View::Results)
        {
            if let Some((ticket, name, language)) = nav.location.take_query() {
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
                    Err(_) => redraw |= nav.location.finish_query(ticket, None),
                }
            }
        }
        redraw
    }

    pub fn update(&mut self, nav: &mut Navigation, now: Instant) -> bool {
        let mut redraw = false;
        // The authenticated web editor can commit a tested custom profile.
        if &self.active != nav.weather.current() || self.city != nav.screen.prefs.location {
            self.apply(nav);
            redraw = true;
        }
        nav.location.enable_online(true);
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
            if nav.weather.checked(job.ticket, response.is_some()) {
                verified = response;
                redraw = true;
            }
        }
        if self.check.is_none() {
            if let Some((ticket, config)) = nav.weather.take_check() {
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
                    redraw |= nav.weather.checked(ticket, false);
                }
            }
        }
        if let Some(config) = nav.weather.take_save() {
            // A desktop preview has no directory, so its edits live only in RAM.
            let ok = self
                .directory
                .as_ref()
                .is_none_or(|dir| config.save(dir, nav.weather.custom()).is_ok());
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
        if let Some(outdoor) = &mut self.outdoor {
            redraw |= outdoor.update(nav, now);
        }
        redraw
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{nav::Page, settings, touch::Pointer};
    use std::time::Duration;

    fn choose(nav: &mut Navigation, index: usize) {
        let p = settings::row(index).center();
        nav.input(Pointer::Down(p));
        assert!(nav.input(Pointer::Up(p)));
        assert_eq!(nav.page, Page::Weather(settings::weather::View::Kind));
    }

    #[test]
    fn reconnect_queues_one_refresh_when_the_forecast_is_visible() {
        use super::super::tests::station;
        let (mut nav, mut panel) = station();
        let now = Instant::now();
        panel.feed.next = Some(now + super::super::REFRESH);
        let mut service = Service {
            active: nav.weather.current().clone(),
            city: nav.screen.prefs.location,
            outdoor: Some(panel),
            ..Service::default()
        };
        nav.page = Page::Sensors;
        service.network_restored();
        service.update(&mut nav, now);
        assert!(service.outdoor.as_ref().unwrap().feed.request.is_none());
        nav.page = Page::Summary;
        service.update(&mut nav, now);
        assert!(service.outdoor.as_ref().unwrap().feed.request.is_some());
    }

    #[test]
    fn successful_selection_reuses_the_checked_forecast_until_refresh() {
        let (mut nav, _) = super::super::tests::station();
        let mut service = Service::default();
        service.apply(&mut nav);
        nav.open_weather();
        choose(&mut nav, 1);
        let (ticket, config) = nav.weather.take_check().unwrap();
        let worker = thread::spawn(|| Ok(super::super::tests::report()));
        while !worker.is_finished() {
            thread::yield_now();
        }
        service.check = Some(Check {
            ticket,
            config,
            city: nav.screen.prefs.location,
            worker,
        });
        let now = Instant::now();
        assert!(service.update(&mut nav, now));
        assert_eq!(nav.weather.current().kind, Kind::OpenMeteoDirect);
        assert!(nav.outdoor_ready());
        nav.page = Page::Summary;
        service.update(&mut nav, now + Duration::from_secs(1));
        let feed = &service.outdoor.as_ref().unwrap().feed;
        assert!(feed.request.is_none());
        assert_eq!(feed.next, Some(now + super::super::REFRESH));
    }

    #[test]
    fn profile_change_waits_for_the_previous_request() {
        let (mut nav, _) = super::super::tests::station();
        // The relay refuses connections, so the fresh request never leaves the host.
        let relay = Config {
            kind: Kind::OpenMeteo,
            url: "127.0.0.1:1".into(),
            ..Config::default()
        };
        nav.weather.load(relay.clone());
        let mut service = Service::default();
        service.apply(&mut nav);
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let worker = thread::spawn(move || {
            let _ = wait.recv();
            Ok(super::super::tests::report())
        });
        service.outdoor.as_mut().unwrap().feed.request = Some(Request {
            worker,
            obsolete: false,
        });
        // A provider change with the same city and hour must still retire
        // the in-flight response before another feed can use it.
        nav.weather.load(Config {
            kind: Kind::Local,
            url: "http://127.0.0.1:1/weather".into(),
            ..Config::default()
        });
        nav.page = Page::Summary;
        let now = Instant::now();
        service.update(&mut nav, now);
        assert_eq!(service.active.kind, Kind::Local);
        let feed = &service.outdoor.as_ref().unwrap().feed;
        assert!(feed.request.as_ref().is_some_and(|r| r.obsolete));
        assert!(!nav.outdoor_ready());

        // Switch to a provider without a feed, then back.
        nav.weather.load(Config::default());
        service.apply(&mut nav);
        assert!(service.outdoor.is_none());
        assert!(service.orphan.is_some());
        nav.weather.load(relay);
        service.apply(&mut nav);
        assert!(service.orphan.is_none());
        let request = service.outdoor.as_ref().unwrap().feed.request.as_ref();
        assert!(request.is_some_and(|r| r.obsolete));
        service.update(&mut nav, now);
        let feed = &service.outdoor.as_ref().unwrap().feed;
        assert!(feed.request.as_ref().is_some_and(|r| r.obsolete));
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while !feed_idle(&service) {
            assert!(Instant::now() < until);
            thread::yield_now();
        }
        // The obsolete report is discarded and a fresh request starts.
        service.outdoor.as_mut().unwrap().next_poll = None;
        service.update(&mut nav, now + Duration::from_secs(2));
        let feed = &service.outdoor.as_ref().unwrap().feed;
        assert!(feed.request.as_ref().is_some_and(|r| !r.obsolete));
        assert!(!nav.outdoor_ready());
    }

    fn feed_idle(service: &Service) -> bool {
        let feed = &service.outdoor.as_ref().unwrap().feed;
        feed.request
            .as_ref()
            .is_some_and(|r| r.worker.is_finished())
    }

    #[test]
    fn first_launch_waits_for_city_and_respects_saved_off() {
        let dir = std::env::temp_dir().join(format!("weather-initial-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut nav = Navigation::co2();
        let mut service = Service::load(&dir, &mut nav);
        assert_eq!(nav.weather.current().kind, Kind::OpenMeteoDirect);
        service.update(&mut nav, Instant::now());
        assert!(service.outdoor.is_none());
        assert!(!dir.join("weather.json").exists());
        nav.screen.prefs.location = Selection::from_key("Europe/Moscow");
        service.apply(&mut nav);
        assert!(service.outdoor.is_some());
        Config::default().save(&dir, None).unwrap();
        assert!(Service::load(&dir, &mut nav).outdoor.is_none());
        assert_eq!(nav.weather.current().kind, Kind::Off);
        fs::write(dir.join("weather.json"), "corrupt").unwrap();
        assert!(Service::load(&dir, &mut nav).outdoor.is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requires public HTTPS access to Open-Meteo"]
    fn direct_forecast_after_one_tap_and_restart() {
        use crate::{locale::Locale, screen::Preferences};
        use std::time::{SystemTime, UNIX_EPOCH};
        let start = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "weather-direct-{}-{}",
            std::process::id(),
            start.as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        // An untouched legacy address must not receive either searches or forecasts
        // once the user has selected the direct provider.
        let relay = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        relay.set_nonblocking(true).unwrap();
        fs::write(
            dir.join("forecast.addr"),
            relay.local_addr().unwrap().to_string(),
        )
        .unwrap();
        let mut prefs = Preferences::default();
        prefs.locale = Locale::En;
        prefs.location = Selection::named("Europe/Moscow", 500096, "Рязань").unwrap();
        prefs.save(&dir).unwrap();
        for first in [true, false] {
            let mut nav = Navigation::co2();
            nav.screen.prefs = Preferences::load_station(&dir, "").unwrap();
            assert_eq!(nav.screen.prefs.location, prefs.location);
            assert_eq!(nav.screen.prefs.clock, prefs.clock);
            nav.sync_display_time(Some(start.as_secs() as i64));
            let mut service = Service::load(&dir, &mut nav);
            if first {
                assert_eq!(nav.weather.current().kind, Kind::OpenMeteo);
                nav.open_weather();
                choose(&mut nav, 1);
            } else {
                assert_eq!(nav.weather.current().kind, Kind::OpenMeteoDirect);
                nav.page = Page::Summary;
            }
            let deadline = Instant::now() + Duration::from_secs(24);
            while !nav.outdoor_ready() {
                assert!(Instant::now() < deadline, "first={first}");
                let utc = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
                nav.sync_display_time(Some(utc.as_secs() as i64));
                service.update(&mut nav, Instant::now());
                thread::sleep(Duration::from_millis(50));
            }
            assert_eq!(nav.weather.current().kind, Kind::OpenMeteoDirect);
            assert!(service
                .outdoor
                .as_ref()
                .unwrap()
                .feed
                .endpoint
                .relay()
                .is_none());
            if first {
                super::super::tests::choose_paris(&mut nav, &mut service);
                prefs = nav.screen.prefs;
                assert_eq!(prefs.location.key(), Some("Europe/Paris"));
                assert!(prefs.location.coordinates().is_some());
                prefs.save(&dir).unwrap();
            }
            assert_eq!(relay.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
