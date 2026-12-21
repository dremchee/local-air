//! Background jobs polled by the display loop. Network and history work stay
//! outside the input/render thread, while replies are applied in loop order.
use super::{
    station_api::{get, mqtt_status},
    system::System,
    wifi::{PanelWifi, WifiStatus},
};
use crate::{Egui, Page, Result};
use air_display::{
    app::history_loader::Loader, outdoor, screen::Mode, services::online::Channel, web,
};
use serde_json::Value;
use std::{
    os::fd::BorrowedFd,
    path::Path,
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub(super) struct Background {
    outdoor: Option<outdoor::Service>,
    link: WifiStatus,
    history: Loader,
    web: web::Service,
    channel: Channel,
    mqtt_job: Option<JoinHandle<Value>>,
    mqtt_next: Instant,
    mqtt_visible: bool,
}

impl Background {
    pub fn new(outdoor: Option<outdoor::Service>, link: WifiStatus) -> Self {
        Self {
            outdoor,
            link,
            history: Loader::default(),
            web: web::Service::default(),
            channel: Channel::default(),
            mqtt_job: None,
            mqtt_next: Instant::now(),
            mqtt_visible: false,
        }
    }

    /// Apply browser and maintenance requests before system controls read
    /// the current preferences. The health query observes the resulting page.
    pub fn maintenance(
        &mut self,
        ui: &mut Egui,
        system: Option<&mut System>,
        full: bool,
        start: Instant,
        now: Instant,
        report_dir: Option<&Path>,
    ) -> bool {
        let mut redraw = false;
        if full {
            let dir = Path::new(mqtt_profile::DIR);
            redraw |= ui.app.broker_io(dir);
            self.channel.poll(dir, now);
            redraw |= ui.app.poll_firmware(dir, now);
            redraw |= ui.app.poll_installation(start.elapsed(), get);
            if let Some(system) = system {
                redraw |= self.web.poll(ui, dir, mqtt_status, get, |nav| {
                    system.save_settings(nav, start.elapsed())
                });
            }
            redraw |= ui.reload_packages();
            if ui.app.navigation.page == Page::Update {
                redraw |= ui.app.maintenance.update.poll();
            }
        }
        self.mqtt_visible = matches!(
            ui.app.navigation.page,
            Page::PrivateCloud | Page::MqttInfo | Page::Broker(_)
        ) && ui.app.screen.mode == Mode::Active;
        if let Some(dir) = report_dir {
            redraw |= ui.app.connectivity.mqtt.report.poll(dir, now);
        }
        if self.mqtt_job.as_ref().is_some_and(|job| job.is_finished()) {
            let status = self.mqtt_job.take().unwrap().join().unwrap_or_default();
            if self.mqtt_visible {
                redraw |= ui.app.update_mqtt(&status);
                ui.app.connectivity.mqtt.refresh = false;
            }
        }
        if self.mqtt_visible
            && self.mqtt_job.is_none()
            && (ui.app.connectivity.mqtt.refresh || now >= self.mqtt_next)
        {
            self.mqtt_job = std::thread::Builder::new()
                .name("mqtt-health".into())
                .spawn(mqtt_status)
                .ok();
            self.mqtt_next = now + Duration::from_secs(2);
            if self.mqtt_job.is_none() {
                ui.app.update_mqtt(&Value::Null);
                ui.app.connectivity.mqtt.refresh = false;
                redraw = true;
            }
        }
        redraw
    }

    /// Apply Wi-Fi and outdoor results after the system has picked display
    /// time. Persist a finished setup before presenting the first home frame.
    pub fn environment(
        &mut self,
        ui: &mut Egui,
        wifi: &mut PanelWifi<'_>,
        system: Option<&mut System>,
        installed: bool,
        start: Instant,
    ) -> Result<(bool, Option<Instant>, Instant)> {
        let mut redraw = false;
        if let Some(feed) = &mut self.outdoor {
            redraw |= feed.update(&mut ui.app, Instant::now());
        }
        redraw |= wifi.update(&mut ui.app)?;
        if let Some(system) = system {
            redraw |= system.persist(&mut ui.app, start.elapsed());
        }
        let (link_redraw, link_frame, now) =
            self.link
                .poll(ui, wifi, &mut self.outdoor, installed, self.mqtt_visible);
        redraw |= link_redraw;
        redraw |= self.history.poll(&mut ui.app, Instant::now(), get);
        Ok((redraw, link_frame, now))
    }

    fn mqtt_busy(&self) -> bool {
        self.mqtt_job.is_some()
    }

    pub fn work_pending(&self, ui: &Egui, wifi: &PanelWifi<'_>) -> bool {
        self.mqtt_busy()
            || ui.app.connectivity.mqtt.report.busy()
            || (matches!(ui.app.navigation.page, Page::Wifi(_)) && wifi.busy())
            || (ui.app.navigation.page == Page::Update
                && ui.app.maintenance.update.state() == air_display::update::State::Checking)
    }

    pub fn mqtt_deadline(&self) -> Option<Instant> {
        (self.mqtt_visible && !self.mqtt_busy()).then_some(self.mqtt_next)
    }

    pub fn wake(&self) -> Option<BorrowedFd<'_>> {
        self.web.wake()
    }

    pub fn join_link(&mut self) {
        self.link.join();
    }
}
