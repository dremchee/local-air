//! Physical LCD brightness and ambient-light access.
use super::*;
use air_display::{
    app::preferences::Preferences,
    app::App,
    screen::{Mode, Screen},
};

const DIR: &str = device_paths::CONFIG;
const LIGHT: &str = "/sys/class/backlight/rk28_bl/brightness";
const ACTUAL: &str = "/sys/class/backlight/rk28_bl/actual_brightness";
const LUX: &str = "/sys/bus/i2c/devices/3-0023/bh1721";

fn number(file: &str) -> Result<u16> {
    Ok(fs::read_to_string(file)?.trim().parse()?)
}

pub(super) fn supported() -> Result<bool> {
    Ok(number("/sys/class/backlight/rk28_bl/max_brightness")? == 1000)
}

pub(super) fn current() -> Result<u16> {
    number(LIGHT)
}

pub(super) fn read_lux() -> Option<u32> {
    fs::read_to_string(LUX).ok()?.trim().parse().ok()
}

pub(super) struct Controls {
    original: u16,
    applied: u16,
    pub actual: u16,
    pub lux: Option<u32>,
}

impl Controls {
    pub fn new(applied: u16, station: bool) -> Self {
        let original = if station {
            applied
        } else {
            std::env::var("AIR_INITIAL_LIGHT")
                .ok()
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(applied)
        }
        .clamp(20, 1000);
        Self {
            original,
            applied,
            actual: applied,
            lux: None,
        }
    }
    pub fn initial(&self) -> u16 {
        self.original
    }
    pub fn applied(&self) -> u16 {
        self.applied
    }

    pub fn sample(
        &mut self,
        screen: &mut Screen,
        read_lux: impl FnOnce() -> Option<u32>,
    ) -> Result<()> {
        if screen.prefs.automatic && screen.mode != Mode::Off {
            self.lux = read_lux();
            if let Some(lux) = self.lux {
                screen.ambient(lux);
            }
        }
        self.actual = number(ACTUAL)?;
        Ok(())
    }

    pub fn apply(&mut self, level: u16) -> Result<()> {
        if level != self.applied {
            fs::write(LIGHT, format!("{level}\n"))?;
            self.applied = level;
            self.actual = number(ACTUAL)?;
        }
        Ok(())
    }

    // Only the existing LCD owner may run this explicit USB check. Exercise the
    // normal controls with isolated preferences, then restore the previous level.
    pub fn verify(&mut self, saved: Preferences) -> Result<String> {
        let mut trial = App::co2();
        trial.screen = Screen::new(saved, self.applied);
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
}
impl Drop for Controls {
    fn drop(&mut self) {
        if self.applied != self.original {
            let _ = fs::write(LIGHT, format!("{}\n", self.original));
        }
    }
}
