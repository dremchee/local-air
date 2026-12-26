//! Stop/guard checks, trial reloads and the independently checked LCD heartbeat.
use super::{
    samples::Samples, station_api::guard, station_panel::Session, system::System, trial,
    wifi::PanelWifi, Panel,
};
use crate::{fs, io, Page, Result};
use air_display::{app::App, screen::Mode, ui::gpu::Lcd, wifi_driver::WifiDriver, Egui};
use std::{
    io::Write,
    ops::ControlFlow,
    path::Path,
    time::{Duration, Instant},
};

pub(super) struct Supervisor<'a> {
    ids: &'a [String],
    session: Option<&'a Session>,
    dev: bool,
    generation: u64,
    next_poll: Instant,
    next_heartbeat: Instant,
}

impl<'a> Supervisor<'a> {
    pub fn new(
        ids: &'a [String],
        session: Option<&'a Session>,
        dev: bool,
        generation: u64,
        start: Instant,
    ) -> Self {
        Self {
            ids,
            session,
            dev,
            generation,
            next_poll: start + Duration::from_millis(400),
            next_heartbeat: start,
        }
    }

    pub fn poll(
        &mut self,
        app: &App,
        wifi: &PanelWifi<'_>,
        mut system: Option<&mut System>,
        samples: &mut Samples,
    ) -> Result<ControlFlow<&'static str, Instant>> {
        if Path::new("panel.stop").exists() {
            return Ok(ControlFlow::Break("panel.stop"));
        }
        let now = Instant::now();
        if now >= self.next_poll {
            if let Some(session) = self.session {
                if let Some(reason) = session.stop_reason()? {
                    return Ok(ControlFlow::Break(reason));
                }
            } else if guard(self.ids).is_err() {
                return Ok(ControlFlow::Break("deadline"));
            }
            if let Some(system) = system
                .as_deref_mut()
                .filter(|_| crate::DEV_TOOLS && self.dev)
            {
                if Path::new("screen.check").is_file() && fs::remove_file("screen.check").is_ok() {
                    let report = if app.touching() || app.screen.mode != Mode::Active {
                        "BUSY wake the screen and release your finger".to_owned()
                    } else {
                        let saved = system.saved_preferences();
                        trial::verify_backlight(&mut system.backlight, saved)
                            .unwrap_or_else(|e| format!("FAILED {e}"))
                    };
                    fs::write("screen.result.tmp", report)?;
                    fs::rename("screen.result.tmp", "screen.result")?;
                }
            }
            // exec keeps the PID and start time checked by the independent monitor.
            // The host publishes a verified binary with an atomic rename.
            if crate::DEV_TOOLS
                && self.dev
                && !app.touching()
                && !wifi.busy()
                && app.power == air_display::system::Power::Closed
                && Path::new("panel.reload").is_file()
                && !Path::new("dev.stop").exists()
            {
                use std::os::unix::process::CommandExt;
                if fs::rename("panel.reload", "air-display").is_ok() {
                    let err = std::process::Command::new("./air-display")
                        .arg("--dev-panel")
                        .args(self.ids)
                        .env(
                            "AIR_INITIAL_LIGHT",
                            system.as_ref().unwrap().backlight.initial().to_string(),
                        )
                        .env("AIR_DISPLAY_GENERATION", (self.generation + 1).to_string())
                        .exec();
                    air_journal::report!("display reload failed: {err}");
                }
            }
            self.next_poll = now + Duration::from_millis(400);
            samples.request();
        }
        Ok(ControlFlow::Continue(now))
    }

    /// Whether to leave a failed display to a new process. The supervisor
    /// starts it and keeps the collector running. Once per session: an output
    /// that fails again stays held, with the web panel available.
    pub fn restart_display(
        &self,
        app: &App,
        wifi: &PanelWifi<'_>,
        lcd: &Lcd,
        start: Instant,
    ) -> bool {
        use air_display::system::Power;
        if self.session.is_none()
            || !lcd.needs_restart(Instant::now(), start.elapsed())
            || matches!(app.power, Power::Requested | Power::Waiting)
            || wifi.busy()
            || air_display::services::busy()
        {
            return false;
        }
        // The session folder is in tmpfs and gone after a reboot.
        let claimed = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open("display.restarted")
            .is_ok();
        if claimed {
            air_journal::report!("restarting the panel after a display failure");
        }
        claimed
    }

    pub fn first_draw_stop(&self, previous_frames: u64) -> Result<Option<&'static str>> {
        if previous_frames == 0 {
            if let Some(session) = self.session {
                return session.stop_reason();
            }
        }
        Ok(None)
    }

    pub fn first_frame(
        &mut self,
        output: &Panel<'_>,
        app: &App,
        ui: &Egui,
        lcd: &mut Lcd,
        samples: &Samples,
        wifi: &mut PanelWifi<'_>,
    ) -> Result<Option<&'static str>> {
        let frames = lcd.frames();
        if frames == 1 {
            if let Some(station) = self.session {
                if let Some(reason) = station.stop_reason()? {
                    return Ok(Some(reason));
                }
                self.publish(output, app, ui, lcd, samples)?;
                wifi.resume();
            }
            if self.dev {
                guard(self.ids)?;
                wifi.resume();
            }
        }
        Ok(None)
    }

    pub fn heartbeat(
        &mut self,
        now: Instant,
        output: &Panel<'_>,
        app: &App,
        ui: &Egui,
        lcd: &mut Lcd,
        samples: &Samples,
        wifi: &mut PanelWifi<'_>,
    ) -> Result<Option<&'static str>> {
        if let Some(station) = self.session {
            if now >= self.next_heartbeat {
                if let Some(reason) = station.stop_reason()? {
                    return Ok(Some(reason));
                }
                self.publish(output, app, ui, lcd, samples)?;
                // The supervisor clears the local receipt only on a fresh
                // supplicant. Also retry interrupted or late startup jobs
                // when the user has left the Wi-Fi page, even with LCD off.
                if !matches!(app.navigation.page, Page::Wifi(_))
                    && wifi.driver.as_ref().is_some_and(WifiDriver::needs_resume)
                {
                    wifi.resume();
                }
            }
        }
        Ok(None)
    }

    fn publish(
        &mut self,
        output: &Panel<'_>,
        app: &App,
        ui: &Egui,
        lcd: &mut Lcd,
        samples: &Samples,
    ) -> Result<()> {
        station_heartbeat(
            output,
            app,
            ui,
            samples.cycle()?,
            lcd,
            samples.display_polls,
        )?;
        self.next_heartbeat = Instant::now() + STATION_HEARTBEAT;
        Ok(())
    }

    pub fn retry_heartbeat(&mut self) {
        self.next_heartbeat = Instant::now();
    }

    pub fn deadline(&self) -> Instant {
        self.next_poll.min(self.next_heartbeat)
    }
}

const STATION_HEARTBEAT: Duration = Duration::from_secs(5);

// Count the last fresh worker poll accepted by the event loop. This sequence
// survives a panel restart and still advances during continuous swipes. The
// on-screen sample may briefly lag until the gesture settles.
fn station_heartbeat(
    output: &Panel<'_>,
    app: &App,
    ui: &Egui,
    cycle: u64,
    lcd: &mut air_display::ui::gpu::Lcd,
    sample: u64,
) -> Result<()> {
    let frames = lcd.frames();
    let fb = lcd.framebuffer(|| output.verify_scanout())?;
    let held = u8::from(lcd.held());
    let light = ui
        .eyes_light_status(app)
        .map_or_else(String::new, |(base, focus, winks)| {
            format!(" eyes_base={base} eyes_focus={focus} eyes_winks={winks}")
        });
    let health = format!(
        "cycle={cycle} sample={sample} frames={frames} page={:?} mode={:?} fb={fb} renderer=mali held={held}{light}\n",
        app.navigation.page, app.screen.mode
    );
    fs::write("panel.next", health)?;
    fs::rename("panel.next", "panel.health")?;
    writeln!(io::stdout().lock(), "panel_heartbeat {cycle}")?;
    Ok(())
}
