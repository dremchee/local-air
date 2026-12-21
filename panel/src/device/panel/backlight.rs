//! Physical display control for the supervised dev and station panels.
use super::*;
use crate::device::{
    clock::{PanelClock, StationTime},
    preferences::Writer,
};
use air_display::system::{self, Power, Supply};
use air_display::{
    app::preferences::Preferences,
    app::App,
    screen::{Mode, Screen},
};
use evdev::raw_stream::RawDevice;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

const DIR: &str = device_paths::CONFIG;
const LIGHT: &str = "/sys/class/backlight/rk28_bl/brightness";
const ACTUAL: &str = "/sys/class/backlight/rk28_bl/actual_brightness";
const LUX: &str = "/sys/bus/i2c/devices/3-0023/bh1721";
const POWER: &str = "/sys/class/power_supply/battery/status";
fn number(file: &str) -> Result<u16> {
    Ok(fs::read_to_string(file)?.trim().parse()?)
}

pub(super) struct Controls {
    key: RawDevice,
    profile: Writer,
    original: u16,
    applied: u16,
    pub actual: u16,
    pub lux: Option<u32>,
    pub short_presses: u32,
    last_read: Option<Duration>,
    next_update: Duration,
    station: bool,
    clock: PanelClock,
}

impl Controls {
    pub fn open(nav: &mut App, station: bool) -> Result<Self> {
        let meta = fs::symlink_metadata(DIR)?;
        if !meta.is_dir()
            || meta.uid() != 0
            || meta.mode() & 0o077 != 0
            || number("/sys/class/backlight/rk28_bl/max_brightness")? != 1000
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
        let applied = number(LIGHT)?;
        nav.screen = Screen::new(prefs, applied);
        nav.navigation.selected = prefs.card;
        nav.resume_guide();
        nav.prefill_guide_city(&ini);
        nav.sensors.can_pm25 = Path::new("pm25.ready").is_file();
        nav.can_shutdown = air_display::system::supported(Path::new("."));
        nav.screen.save_error = !writable;
        if station {
            nav.sync_pm25(nav.sensors.can_pm25, &prefs);
        }
        let original = if station {
            applied
        } else {
            std::env::var("AIR_INITIAL_LIGHT")
                .ok()
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(applied)
        }
        .clamp(20, 1000);
        let mut controls = Self {
            key,
            profile: Writer::new(prefs, writable, station),
            original,
            applied,
            actual: applied,
            lux: None,
            short_presses: 0,
            last_read: None,
            next_update: Duration::ZERO,
            station,
            clock: PanelClock::default(),
        };
        // The splash is already on scanout, possibly with the LCD still dimmed.
        if station {
            controls.apply(nav.screen.brightness())?;
        }
        Ok(controls)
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

    pub fn initial(&self) -> u16 {
        self.original
    }
    fn apply(&mut self, level: u16) -> Result<()> {
        if level != self.applied {
            fs::write(LIGHT, format!("{level}\n"))?;
            self.applied = level;
            self.actual = number(ACTUAL)?;
        }
        Ok(())
    }

    // Only the existing LCD owner may run this explicit USB check. Exercise the
    // normal controls with isolated preferences, then restore the previous level.
    pub fn verify(&mut self) -> Result<String> {
        let mut trial = App::co2();
        trial.screen = Screen::new(self.profile.saved, self.applied);
        trial.navigation.page = Page::Light;
        let tap = |nav: &mut App, x, y| {
            nav.input(Pointer::button(x, y, true));
            nav.input(Pointer::button(x, y, false));
        };
        if trial.screen.prefs.automatic {
            tap(&mut trial, 545., 379.);
        }
        tap(&mut trial, 174., 479.);
        let manual = trial.screen.brightness();
        if manual != 51 || trial.screen.prefs.automatic {
            return Err("manual slider failed".into());
        }
        let dir = Path::new(DIR).join(format!(".screen-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let round_trip = trial
            .screen
            .prefs
            .save(&dir)
            .and_then(|_| Preferences::load(&dir, ""));
        let _ = fs::remove_file(dir.join("display.json"));
        fs::remove_dir(&dir)?;
        if round_trip? != trial.screen.prefs {
            return Err("profile round trip failed".into());
        }
        let before = self.applied;
        let test = (|| -> Result<()> {
            self.apply(manual)?;
            if number(ACTUAL)? != manual {
                return Err("manual readback failed".into());
            }
            trial.power_key(true, Duration::ZERO);
            trial.power_key(false, Duration::from_millis(160));
            self.apply(trial.screen.brightness())?;
            if number(ACTUAL)? != 5 {
                return Err("screen dimming failed".into());
            }
            tap(&mut trial, 545., 379.);
            self.apply(trial.screen.brightness())?;
            if number(ACTUAL)? != manual
                || trial.screen.prefs.automatic
                || trial.screen.mode != Mode::Active
            {
                return Err("touch wake failed".into());
            }
            Ok(())
        })();
        self.apply(before)?;
        if number(ACTUAL)? != before {
            return Err("initial brightness not restored".into());
        }
        test?;
        Ok(format!(
            "PASS profile=ok manual={manual} dim=5 wake={manual} restored={before}"
        ))
    }
    pub fn update(&mut self, ui: &mut Egui, start: Instant, state: &StationTime) -> Result<bool> {
        let now = start.elapsed();
        // Share a sample when auto-brightness and Eyes are due together.
        let lux =
            std::cell::LazyCell::new(|| fs::read_to_string(LUX).ok()?.trim().parse::<u32>().ok());
        let read_lux = || *lux;
        ui.poll_eyes_light(now, read_lux);
        let nav = &mut ui.app;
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
        if self.profile.commit_reset(nav, Path::new(DIR)) {
            self.last_read = None;
            redraw = true;
        }
        let wall = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok();
        let observed = Instant::now();
        let utc = self.clock.utc(wall, state, observed);
        redraw |= nav.screen.clock_unavailable != utc.is_none();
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
            redraw |= ui.update_supply(&status);
            let nav = &mut ui.app;
            if self.station
                && nav.can_shutdown
                && nav.power != Power::Waiting
                && system::shutdown_pending(Path::new("."))
            {
                nav.power = Power::Waiting;
                redraw |= nav.screen.mode == Mode::Active;
            }
            let s = &mut nav.screen;
            if s.prefs.automatic && s.mode != Mode::Off {
                self.lux = read_lux();
                if let Some(lux) = self.lux {
                    s.ambient(lux);
                }
            }
            self.actual = number(ACTUAL)?;
        }
        let nav = &mut ui.app;
        let s = &mut nav.screen;
        let seconds = utc.map_or(0, |_| s.prefs.clock.seconds_since_midnight(s.unix));
        let minute = s.seconds / 60;
        let old_mode = s.mode;
        let changed = s.tick_with_supply(now, seconds, ui.supply.map(Supply::external));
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
        if self.applied == 5 && s.mode != Mode::Off {
            redraw = true;
        }
        self.apply(s.brightness())?;
        Ok(redraw)
    }

    pub fn web_save(&mut self, nav: &mut App, now: Duration) -> bool {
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
impl Drop for Controls {
    fn drop(&mut self) {
        if self.applied != self.original {
            let _ = fs::write(LIGHT, format!("{}\n", self.original));
        }
    }
}
