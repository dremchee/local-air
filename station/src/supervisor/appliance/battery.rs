//! Low-charge shutdown belongs to the persistent appliance. Neither a boot
//! trial nor a replacement panel owns a separate battery shutdown path.
use super::{panel, Session};
use std::{fs, os::unix::fs::MetadataExt, path::Path, time::Instant};

pub(super) struct Monitor<'a> {
    root: &'a Path,
    previous: Option<Instant>,
    sent: bool,
}

impl<'a> Monitor<'a> {
    pub(super) fn new(root: &'a Path) -> Self {
        Self {
            root,
            previous: None,
            sent: false,
        }
    }

    fn low(&self) -> bool {
        let battery = self.root.join("sys/class/power_supply/battery");
        let read = |key| fs::read_to_string(battery.join(key)).ok();
        // Never use a cached percentage or infer discharge from an error.
        read("capacity").is_some_and(|v| {
            let n = v.trim();
            n.bytes().all(|c| c.is_ascii_digit()) && matches!(n.parse::<u8>(), Ok(0..=9))
        }) && read("present").is_some_and(|v| v.trim() == "1")
            && read("status").is_some_and(|v| v.trim() == "Discharging")
    }

    fn persistent(&self, dir: &Path) -> bool {
        let bundle = self.root.join(device_paths::BIN.trim_start_matches('/'));
        let control = self.root.join("tmp/air-appliance");
        let regular = |p| fs::symlink_metadata(p).ok().filter(|m| m.is_file());
        let Some(start) = regular(self.root.join("data/etc/init.d/start.sh")) else {
            return false;
        };
        if regular(bundle.join("keep")).is_none()
            || regular(control.join("ready")).is_none_or(|m| m.len() == 0)
            || !fs::read_to_string(control.join("session"))
                .is_ok_and(|s| Path::new(s.trim_end()) == dir)
        {
            return false;
        }
        let linked = |m: &fs::Metadata| (m.dev(), m.ino()) == (start.dev(), start.ino());
        let Some(launcher) = regular(bundle.join("launcher")) else {
            return false;
        };
        if linked(&launcher) {
            return true;
        }
        // Arming an update replaces the boot link while this supervisor
        // continues running. A staged directory alone must not enable shutdown.
        let updates = self
            .root
            .join(device_paths::UPDATES.trim_start_matches('/'));
        let directory = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
        directory(&updates)
            && [device_paths::PANEL_STAGE, device_paths::PAIR_STAGE]
                .into_iter()
                .any(|name| {
                    let stage = updates.join(name);
                    directory(&stage)
                        && regular(stage.join("switch")).as_ref().is_some_and(linked)
                        && directory(&stage.join("next"))
                        && regular(stage.join("next/launcher")).is_some()
                        && regular(stage.join("next/keep")).is_some()
                })
    }

    pub(super) fn reset_sample(&mut self) {
        self.previous = None;
    }

    pub(super) fn observe(&mut self, dir: &Path, session: &Session, now: Instant) {
        if self.sent {
            return;
        }
        let previous = self.previous.take();
        if !self.low()
            || !self.persistent(dir)
            || !panel::can_switch(dir)
            || !matches!(dir.join("panel.stop").try_exists(), Ok(false))
        {
            return;
        }
        // Two fresh cycles reject a transient zero during a power transition.
        // Never combine readings across a stalled or restarting display.
        self.previous = Some(now);
        if let Some(t) = previous {
            match now.saturating_duration_since(t).as_secs() {
                0 => self.previous = Some(t),
                1..=5 => self.sent = session.request_low_battery().unwrap_or(false),
                _ => (),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supervisor::shutdown::fixture;
    use std::os::unix::fs::symlink;
    use std::time::Duration;

    const BAT: &str = "sys/class/power_supply/battery";
    const START: &str = "data/etc/init.d/start.sh";

    fn setup(s: &Session, dir: &Path) {
        s.arm().unwrap();
        for path in [
            BAT,
            device_paths::BIN.trim_start_matches('/'),
            "data/etc/init.d",
            "tmp/air-appliance",
        ] {
            fs::create_dir_all(dir.join(path)).unwrap();
        }
        let bat = dir.join(BAT);
        fs::write(bat.join("capacity"), "9\n").unwrap();
        fs::write(bat.join("present"), "1\n").unwrap();
        fs::write(bat.join("status"), "Discharging\n").unwrap();
        fs::write(
            dir.join("tmp/air-appliance/session"),
            format!("{}\n", dir.display()),
        )
        .unwrap();
        fs::write(dir.join("tmp/air-appliance/ready"), "20\n").unwrap();
        let bundle = dir.join(device_paths::BIN.trim_start_matches('/'));
        fs::write(bundle.join("keep"), []).unwrap();
        fs::write(bundle.join("launcher"), "boot").unwrap();
        fs::hard_link(bundle.join("launcher"), dir.join(START)).unwrap();
    }

    #[test]
    fn only_a_present_discharging_battery_below_ten_qualifies() {
        fixture("charge-fields", |session, dir| {
            setup(session, dir);
            let m = Monitor::new(dir);
            let bat = dir.join(BAT);
            for (file, values) in [
                (
                    "status",
                    &["Full", "Charging", "Unknown", "Not charging", ""][..],
                ),
                ("present", &["0", "unknown", ""][..]),
                (
                    "capacity",
                    &["10", "100", "101", "-1", "+1", "", "9%", "9\n9"][..],
                ),
            ] {
                let key = bat.join(file);
                let good = fs::read(&key).unwrap();
                for value in values {
                    fs::write(&key, value).unwrap();
                    assert!(!m.low(), "{file}={value}");
                }
                fs::remove_file(&key).unwrap();
                assert!(!m.low());
                fs::write(&key, good).unwrap();
                assert!(m.low());
            }
            fs::write(bat.join("capacity"), "0").unwrap();
            assert!(m.low());
        });
    }

    #[test]
    fn promotion_must_really_have_installed_our_next_boot_hook() {
        fixture("charge-trial", |session, dir| {
            setup(session, dir);
            let m = Monitor::new(dir);
            let start = dir.join(START);
            let bundle = dir.join(device_paths::BIN.trim_start_matches('/'));
            fs::remove_file(bundle.join("keep")).unwrap();
            assert!(!m.persistent(dir));
            fs::remove_file(&start).unwrap();
            fs::copy(bundle.join("launcher"), &start).unwrap();
            fs::write(bundle.join("keep"), []).unwrap();
            assert!(!m.persistent(dir));
            fs::remove_file(&start).unwrap();
            symlink(bundle.join("launcher"), &start).unwrap();
            assert!(!m.persistent(dir));
            fs::remove_file(&start).unwrap();
            fs::hard_link(bundle.join("launcher"), &start).unwrap();
            assert!(m.persistent(dir));
            let control = dir.join("tmp/air-appliance");
            fs::write(control.join("session"), "/tmp/old").unwrap();
            assert!(!m.persistent(dir));
            fs::write(control.join("session"), dir.as_os_str().as_encoded_bytes()).unwrap();
            fs::remove_file(control.join("ready")).unwrap();
            assert!(!m.persistent(dir));
        });
    }

    #[test]
    fn fresh_samples_one_request_and_no_override_of_manual_or_stop() {
        fixture("charge-ticket", |s, dir| {
            setup(s, dir);
            let mut monitor = Monitor::new(dir);
            let start = Instant::now();
            let sample = |m: &mut Monitor<'_>, second| {
                m.observe(dir, s, start + Duration::from_secs(second))
            };
            for marker in [
                "station.stop",
                "panel.stop",
                "return.request",
                "shutdown.request",
            ] {
                let path = dir.join(marker);
                fs::write(&path, "manual").unwrap();
                sample(&mut monitor, 0);
                sample(&mut monitor, 2);
                assert!(!monitor.sent);
                assert_eq!(fs::read_to_string(&path).unwrap(), "manual");
                fs::remove_file(path).unwrap();
            }
            sample(&mut monitor, 4);
            let status = dir.join(BAT).join("status");
            fs::write(&status, "Charging").unwrap();
            sample(&mut monitor, 6);
            fs::write(&status, "Discharging").unwrap();
            sample(&mut monitor, 8);
            sample(&mut monitor, 16);
            monitor.reset_sample();
            sample(&mut monitor, 18);
            sample(&mut monitor, 18);
            assert!(!s.requested().unwrap());
            sample(&mut monitor, 20);
            assert!(s.requested().unwrap());
            sample(&mut monitor, 22);
            assert!(!s.requested().unwrap());
            assert!(!dir.join("shutdown.ready").exists());
        });
    }

    #[test]
    fn low_charge_uses_the_clean_pair_exit_even_with_a_queued_panel_change() {
        use super::super::{
            supervise,
            tests::{command, LIMITS},
        };
        fixture("charge-pair", |session, dir| {
            setup(session, dir);
            link_start(dir, &stage(dir, device_paths::PANEL_STAGE).join("switch"));
            let worker = command(
                dir,
                r#"
                echo "heartbeat 20"
                while test ! -f pair.health; do sleep 0.01; done
                echo "heartbeat 21"
                n=0
                while test ! -f shutdown.request && test "$n" -lt 160; do
                    sleep 0.02
                    n=$((n+1))
                done
                cmp shutdown.token shutdown.request
                rm shutdown.request
                mv shutdown.token shutdown.done
            "#,
            );
            let display = r#"
                echo "panel_heartbeat 20"
                while test ! -f pair.health; do sleep 0.01; done
                sleep 1.1
                umask 077
                printf '%064d\n' 0 >panel.request
                echo "panel_heartbeat 21"
                while test ! -e panel.stop; do sleep 0.01; done
                : >released
            "#;
            let limits = super::super::Limits {
                silence: Duration::from_secs(3),
                ..LIMITS
            };
            supervise(
                dir,
                session,
                worker,
                |_, version| {
                    assert_eq!(version, "base");
                    Ok(command(dir, display))
                },
                limits,
                Monitor::new(dir),
            )
            .unwrap();
            assert!(dir.join("released").is_file());
            assert!(dir.join("shutdown.ready").is_file());
        });
    }

    const STAGES: [&str; 2] = [device_paths::PANEL_STAGE, device_paths::PAIR_STAGE];

    fn stage(dir: &Path, name: &str) -> std::path::PathBuf {
        let stage = dir
            .join(device_paths::UPDATES.trim_start_matches('/'))
            .join(name);
        fs::create_dir_all(stage.join("next")).unwrap();
        fs::write(stage.join("switch"), "switch").unwrap();
        fs::write(stage.join("next/keep"), []).unwrap();
        fs::write(stage.join("next/launcher"), "next").unwrap();
        stage
    }

    /// Atomically replaces start.sh, the way the installer does.
    fn replace_start(dir: &Path, place: impl FnOnce(&Path)) {
        let tmp = dir.join("data/etc/init.d/.start.sh.new");
        place(&tmp);
        fs::rename(&tmp, dir.join(START)).unwrap();
    }

    fn link_start(dir: &Path, target: &Path) {
        replace_start(dir, |tmp| fs::hard_link(target, tmp).unwrap());
    }

    #[test]
    fn deferred_update_hook_keeps_low_charge_shutdown() {
        for (name, id) in STAGES
            .into_iter()
            .zip(["charge-update-panel", "charge-update-pair"])
        {
            fixture(id, |s, dir| {
                setup(s, dir);
                let switch = stage(dir, name).join("switch");
                link_start(dir, &switch);
                let mut m = Monitor::new(dir);
                assert!(m.persistent(dir), "{name}");
                let start = Instant::now();
                m.observe(dir, s, start);
                assert!(!dir.join("shutdown.request").exists(), "{name}");
                m.observe(dir, s, start + Duration::from_secs(2));
                assert!(dir.join("shutdown.request").is_file(), "{name}");
                assert!(s.requested().unwrap(), "{name}");
            });
        }
    }

    #[test]
    fn deferred_update_hook_must_be_a_real_listed_stage() {
        fixture("charge-update-reject", |s, dir| {
            setup(s, dir);
            let m = Monitor::new(dir);
            for name in STAGES {
                let stage = stage(dir, name);
                let switch = stage.join("switch");
                replace_start(dir, |tmp| {
                    fs::copy(&switch, tmp).unwrap();
                });
                assert!(!m.persistent(dir), "{name} copy");
                replace_start(dir, |tmp| symlink(&switch, tmp).unwrap());
                assert!(!m.persistent(dir), "{name} symlink");
                link_start(dir, &switch);
                fs::remove_file(stage.join("next/keep")).unwrap();
                assert!(!m.persistent(dir), "{name} without next/keep");
                fs::write(stage.join("next/keep"), []).unwrap();
                assert!(m.persistent(dir), "{name}");
                fs::rename(stage.join("next"), stage.join("moved")).unwrap();
                symlink("moved", stage.join("next")).unwrap();
                assert!(!m.persistent(dir), "{name} symlinked next");
            }
            for name in ["panel-a", "pair-a", "other"] {
                let switch = stage(dir, name).join("switch");
                link_start(dir, &switch);
                assert!(!m.persistent(dir), "{name} is not a listed stage");
            }
        });
    }
}
