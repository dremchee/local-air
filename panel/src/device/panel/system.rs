//! Coordinate system input, clock recovery, profile commits and screen timing.
use super::backlight::{self, Backlight};
use crate::{
    device::{
        clock::{PanelClock, StationTime},
        preferences::Writer,
    },
    fs, io, Egui, Page, Result,
};
use air_display::{
    app::{preferences::Preferences, App},
    screen::{Mode, Screen},
    system::{self, Power, Supply},
};
use evdev::raw_stream::RawDevice;
use std::{
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    time::{Duration, Instant},
};

const DIR: &str = device_paths::CONFIG;
const POWER: &str = "/sys/class/power_supply/battery/status";

pub(super) struct System {
    pub backlight: Backlight,
    profile: Writer,
    key: RawDevice,
    pub short_presses: u32,
    last_read: Option<Duration>,
    next_update: Duration,
    station: bool,
    clock: PanelClock,
}

impl System {
    pub fn open(nav: &mut App, station: bool) -> Result<Self> {
        let meta = fs::symlink_metadata(DIR)?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o077 != 0 || !backlight::supported()?
        {
            return Err("unexpected CGS1 display or settings directory".into());
        }
        let keyfile = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open("/dev/input/event1")?;
        let key = RawDevice::from_fd(keyfile.into())?;
        if key.name() != Some("rk816_pwrkey") {
            return Err("unexpected power button".into());
        }
        let ini = fs::read_to_string("/data/etc/setting.ini")?;
        let (prefs, writable) = if station {
            Preferences::station_start(Path::new(DIR), &ini)
        } else {
            match Preferences::load(Path::new(DIR), &ini) {
                Ok(p) => (p, true),
                Err(_) => (Preferences::from_vendor(&ini), false),
            }
        };
        let applied = backlight::current()?;
        nav.screen = Screen::new(prefs, applied);
        nav.navigation.selected = prefs.card;
        nav.resume_guide();
        nav.prefill_guide_city(&ini);
        nav.sensors.can_pm25 = Path::new("pm25.ready").is_file();
        nav.can_shutdown = system::supported(Path::new("."));
        nav.screen.save_error = !writable;
        if station {
            nav.sync_pm25(nav.sensors.can_pm25, &prefs);
        }
        let mut backlight = Backlight::new(applied, station);
        // The splash is already on scanout, possibly with the LCD still dimmed.
        if station {
            backlight.apply(nav.screen.brightness())?;
        }
        Ok(Self {
            backlight,
            profile: Writer::new(prefs, writable, station),
            key,
            short_presses: 0,
            last_read: None,
            next_update: Duration::ZERO,
            station,
            clock: PanelClock::default(),
        })
    }

    pub fn due(&self, now: Duration) -> bool {
        now >= self.next_update
    }

    pub fn wait_input(
        &self,
        touch: &RawDevice,
        wake: Option<std::os::fd::BorrowedFd<'_>>,
        start: Instant,
        deadline: Instant,
    ) -> io::Result<()> {
        let until = deadline.min(start + self.next_update);
        air_display::input::idle::wait_with(
            touch,
            &self.key,
            wake,
            until.saturating_duration_since(Instant::now()),
        )
    }

    fn poll_key(&mut self, nav: &mut App, now: Duration) -> Result<bool> {
        let mut redraw = false;
        match self.key.fetch_events() {
            Ok(events) => {
                for e in events {
                    if e.event_type().0 == 1
                        && e.code() == 116
                        && matches!(e.value(), 0 | 1)
                        && nav.power_key(e.value() == 1, now)
                    {
                        self.short_presses += 1;
                        redraw = true;
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => (),
            Err(e) => return Err(e.into()),
        }
        Ok(redraw)
    }

    fn sync_clock(
        &mut self,
        nav: &mut App,
        now: Duration,
        state: &StationTime,
    ) -> (Option<Duration>, Instant, bool) {
        let wall = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok();
        let observed = Instant::now();
        let utc = self.clock.utc(wall, state, observed);
        let mut redraw = nav.screen.clock_unavailable != utc.is_none();
        if self.station {
            use crate::device::recovery;
            let dir = Path::new(".");
            let minimum = if utc.is_none() {
                recovery::offer(dir).map(|(_, min)| min)
            } else {
                None
            };
            redraw |= nav.clock_recovery(
                now,
                utc.is_some(),
                minimum,
                |target| recovery::send(dir, target).ok(),
                |poll| recovery::result(dir, poll),
            );
        }
        nav.sync_display_time(utc.map(|utc| utc.as_secs() as i64));
        (utc, observed, redraw)
    }

    pub fn update(&mut self, ui: &mut Egui, start: Instant, state: &StationTime) -> Result<bool> {
        let now = start.elapsed();
        // Share a sample when auto-brightness and Eyes are due together.
        let lux = std::cell::LazyCell::new(backlight::read_lux);
        let read_lux = || *lux;
        ui.poll_eyes_light(now, read_lux);
        let nav = &mut ui.app;
        let mut redraw = self.poll_key(nav, now)?;
        if self.profile.commit_reset(nav, Path::new(DIR)) {
            self.last_read = None;
            redraw = true;
        }
        let (utc, observed, clock_changed) = self.sync_clock(nav, now, state);
        redraw |= clock_changed;
        if self.station {
            // The marker is scoped to the current session. A stored opt-in
            // from a development handoff cannot authorize PM2.5 by itself.
            let ready = fs::symlink_metadata("pm25.ready").is_ok_and(|m| m.is_file());
            redraw |= self.profile.pm25_ready(nav, ready);
        }
        let touching = nav.touching();
        if touching {
            nav.screen.touch(now);
        }
        if self
            .last_read
            .is_none_or(|last| now.saturating_sub(last) >= Duration::from_secs(1))
        {
            self.last_read = Some(now);
            let status = fs::read_to_string(POWER).unwrap_or_default();
            redraw |= ui.app.update_supply(&status);
            let nav = &mut ui.app;
            if self.station
                && nav.can_shutdown
                && nav.power != Power::Waiting
                && system::shutdown_pending(Path::new("."))
            {
                nav.power = Power::Waiting;
                redraw |= nav.screen.mode == Mode::Active;
            }
            let screen = &mut nav.screen;
            if screen.prefs.automatic && screen.mode != Mode::Off {
                self.backlight.lux = read_lux();
                if let Some(lux) = self.backlight.lux {
                    screen.ambient(lux);
                }
            }
            self.backlight.refresh_actual()?;
        }
        let nav = &mut ui.app;
        let s = &mut nav.screen;
        let seconds = utc.map_or(0, |_| s.prefs.clock.seconds_since_midnight(s.unix));
        let minute = s.seconds / 60;
        let old_mode = s.mode;
        let changed = s.tick_with_supply(now, seconds, nav.supply.map(Supply::external));
        if self.station {
            let read_due = self.last_read.unwrap_or(now) + Duration::from_secs(1);
            self.next_update = read_due
                .min(s.next_deadline(observed.duration_since(start), utc.unwrap_or_default()));
        }
        redraw |= old_mode != s.mode
            || (s.mode == Mode::Active
                && minute != s.seconds / 60
                && matches!(
                    nav.navigation.page,
                    Page::Sensors
                        | Page::Quick
                        | Page::Light
                        | Page::Summary
                        | Page::Carousel(_)
                        | Page::DateTime(_)
                ));
        redraw |= changed
            && (s.mode != Mode::Active
                || matches!(nav.navigation.page, Page::Screen | Page::Light));
        // Repaint on wake even when returning to a page with no slider.
        if self.backlight.applied() == 5 && s.mode != Mode::Off {
            redraw = true;
        }
        self.backlight.apply(s.brightness())?;
        Ok(redraw)
    }

    pub fn saved_preferences(&self) -> Preferences {
        self.profile.saved
    }

    pub fn save_settings(&mut self, nav: &mut App, now: Duration) -> bool {
        self.profile.flush(nav, Path::new(DIR), now);
        self.profile.is_saved(nav)
    }

    pub fn persist(&mut self, nav: &mut App, now: Duration) -> bool {
        let mut redraw = self.profile.flush(nav, Path::new(DIR), now);
        redraw |= nav.commit_install_restart(self.profile.is_saved(nav), now);
        if nav.power == Power::Requested {
            nav.power =
                if self.profile.is_saved(nav) && system::request_shutdown(Path::new(".")).is_ok() {
                    Power::Waiting
                } else {
                    Power::Failed
                };
            redraw = true;
        }
        redraw
    }
}
