//! System controls coordinate the screen with the independent profile writer.
use super::backlight::Controls;
use crate::{
    device::{clock::StationTime, preferences::Writer},
    Egui, Result,
};
use air_display::{
    app::App,
    system::{self, Power},
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(super) struct System {
    pub backlight: Controls,
    pub profile: Writer,
}

impl System {
    pub fn open(nav: &mut App, station: bool) -> Result<Self> {
        let (backlight, profile) = Controls::open(nav, station)?;
        Ok(Self { backlight, profile })
    }

    pub fn update(&mut self, ui: &mut Egui, start: Instant, state: &StationTime) -> Result<bool> {
        self.backlight.update(ui, &mut self.profile, start, state)
    }

    pub fn save_settings(&mut self, nav: &mut App, now: Duration) -> bool {
        self.profile
            .flush(nav, Path::new(device_paths::CONFIG), now);
        self.profile.is_saved(nav)
    }

    pub fn persist(&mut self, nav: &mut App, now: Duration) -> bool {
        let mut redraw = self
            .profile
            .flush(nav, Path::new(device_paths::CONFIG), now);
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
