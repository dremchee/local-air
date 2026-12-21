//! Wi-Fi driver ownership for the panel, kept off the input and render thread.
use super::*;

// Never run a network operation on the input/render thread. A preview or
// short panel trial has no driver and cannot change the device's network.
pub(super) struct PanelWifi<'a> {
    pub(super) ids: &'a [String],
    pub(super) station: Option<&'a station_panel::Session>,
    pub(super) driver: Option<WifiDriver>,
    pub(super) visible: bool,
    pub(super) submitted: Option<Instant>,
    pub(super) reconnecting: bool,
    pub(super) expired: bool,
}

impl PanelWifi<'_> {
    pub(super) fn resume(&mut self) {
        let driver = self.driver.take().unwrap_or_default();
        // Station startup has its own bounded wait for wlan0 before joining.
        if driver.resume() && self.station.is_none() {
            self.submitted = Some(Instant::now());
        }
        self.driver = Some(driver);
    }

    pub(super) fn busy(&self) -> bool {
        self.driver.as_ref().is_some_and(WifiDriver::busy)
    }

    pub(super) fn stop(&mut self) -> Result<()> {
        if let Some(driver) = self.driver.take() {
            if self.station.is_some() {
                let _ = driver.stop();
                return Ok(());
            }
            let ids = self.ids;
            // The sensor worker may have exited before panel.stop was delivered.
            // Only restore while the original watchdog is still suspended.
            driver.cancel();
            if process(&ids[0], &ids[1], "(watchdog.sh)", Some("1"))
                .as_deref()
                .ok()
                == Some("T")
                && process(&ids[2], &ids[3], "(SnowApp)", Some(&ids[0]))
                    .as_deref()
                    .ok()
                    == Some("Z")
                && !driver.stop()
            {
                return Err("could not restore the wireless session".into());
            }
        }
        Ok(())
    }

    pub(super) fn cloud_visible(&self, nav: &App) -> bool {
        self.station.is_some()
            && nav.navigation.page == Page::PrivateCloud
            && nav.screen.mode == Mode::Active
            && nav.power == air_display::system::Power::Closed
            && !nav.connectivity.wifi.read_only
    }

    pub(super) fn update(&mut self, nav: &mut App) -> Result<bool> {
        let on_wifi = matches!(nav.navigation.page, Page::Wifi(_));
        let visible = on_wifi && nav.screen.mode == Mode::Active;
        let cloud = self.cloud_visible(nav);
        let mut redraw = on_wifi && !visible;
        if !cloud {
            nav.connectivity.wifi_reconnect = Default::default();
        }
        if !visible && (self.visible || on_wifi) {
            nav.close_wifi();
        }
        if let Some(driver) = &self.driver {
            // Cancel a pending join on exit, or a startup retry when the
            // user opens the list to choose a different network.
            if self.visible != visible
                && driver.busy()
                && (self.submitted.is_some() || !driver.recovering())
            {
                driver.cancel();
            }
            // The editor, startup recovery and Private Cloud share a worker.
            // Drain a cancelled retry before accepting an editor request.
            if self.reconnecting && !nav.connectivity.wifi_reconnect.waiting() {
                driver.cancel();
            }
            let event = driver.poll();
            if self.reconnecting {
                if !driver.busy() {
                    self.reconnecting = false;
                    if nav.connectivity.wifi_reconnect.waiting() {
                        nav.connectivity
                            .wifi_reconnect
                            .finish(event, Instant::now());
                        nav.connectivity.mqtt.refresh = true;
                        redraw = true;
                    }
                }
            } else if let Some(event) = event {
                if self.submitted.take().is_some() {
                    redraw |= nav.wifi_reply(event);
                }
            }
            if !driver.busy() {
                self.expired = false;
                self.submitted = None;
            }
            // One final bound above the driver's association and DHCP timers.
            // Drain late replies without delivering them to a new request.
            if self
                .submitted
                .is_some_and(|t| t.elapsed() > Duration::from_secs(55))
            {
                driver.cancel();
                self.submitted = None;
                self.expired = true;
                redraw |= nav.wifi_reply(WifiEvent::Error(WifiFailure::Timeout));
            }
        }
        if let (Some(station), Some(driver)) = (self.station.filter(|_| cloud), &self.driver) {
            redraw |= nav.connectivity.wifi_reconnect.expire(Instant::now());
            if nav.connectivity.wifi_reconnect.take_request() {
                if station.stop_reason()?.is_none() && driver.reconnect_saved() {
                    self.reconnecting = true;
                } else {
                    nav.connectivity.wifi_reconnect.finish(None, Instant::now());
                }
                redraw = true;
            }
        }
        self.visible = visible;
        if (visible || nav.connectivity.wifi.web_scan_pending()) && (!self.busy() || self.expired) {
            if let Some(command) = nav.connectivity.wifi.take_request() {
                let accepted = if let Some(driver) = &self.driver {
                    let running = if let Some(station) = self.station {
                        station.stop_reason()?.is_none()
                    } else {
                        guard(self.ids)?;
                        !Path::new("dev.stop").exists() && !Path::new("panel.stop").exists()
                    };
                    running && !self.expired && driver.send(command)
                } else {
                    false
                };
                if accepted {
                    self.submitted = Some(Instant::now());
                } else {
                    redraw |= nav.wifi_reply(WifiEvent::Error(WifiFailure::Unavailable));
                }
            }
        }
        Ok(redraw)
    }
}

impl Drop for PanelWifi<'_> {
    fn drop(&mut self) {
        // A failed render or lost HTTP connection can unwind the loop before
        // panel.stop. A successful exec deliberately bypasses this cleanup.
        if self.stop().is_err() {
            air_journal::report!("wireless cleanup failed");
        }
    }
}
