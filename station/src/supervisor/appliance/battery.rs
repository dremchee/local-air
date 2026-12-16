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
mod tests;
