//! The device state behind the simulator's side panel: what Wi-Fi, the
//! broker, the web server, the update channel and the sensors answer. Every
//! answer is made up here. No network, file or device of the host is used
//! except a temporary folder for the broker settings.
use air_display::{
    app::{installation, App},
    nav::Page,
    services::online::Simulated,
    system::Power,
    web::{Approval, Purpose},
    wifi::{Command, Event, Failure, Network, Security},
    wifi_driver::Link,
    KEYS,
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

/// How long the simulated work takes, so its progress can be seen.
const WORK: Duration = Duration::from_millis(1500);
const HOME: &str = "Home Wi-Fi";
const ADDRESS: &str = "http://192.168.1.20";

/// A closed list of options with the names the side panel shows.
pub trait Choice: Copy + PartialEq + 'static {
    const ALL: &'static [(Self, &'static str)];

    fn label(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(choice, _)| *choice == self)
            .map_or("", |(_, label)| label)
    }
}

macro_rules! choices {
    ($(#[$doc:meta])* $name:ident { $($option:ident = $label:literal,)+ }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($option,)+ }
        impl Choice for $name {
            const ALL: &'static [(Self, &'static str)] = &[$((Self::$option, $label),)+];
        }
    };
}

choices!(
    /// What a scan for networks finds.
    Scan {
        Networks = "Three networks",
        Nothing = "No networks",
        Failure = "Adapter fails",
    }
);
choices!(
    /// How joining a network ends.
    Join {
        Success = "Connects",
        Password = "Wrong password",
        Timeout = "Times out",
    }
);
choices!(Broker {
    Disabled = "Disabled",
    Checking = "Checking",
    Applying = "Applying settings",
    Connected = "Connected",
    Disconnected = "No connection",
    Rejected = "Settings rejected",
    Unavailable = "No answer",
});
choices!(Web {
    Off = "Off",
    On = "On",
    Initial = "On, first password",
    NoAddress = "On, no address",
    Failed = "Failed to start",
    Login = "Asks: sign in",
    Install = "Asks: install update",
    Restore = "Asks: restore backup",
});
choices!(Sensor {
    Live = "Measuring",
    Warming = "Warming up",
    Stale = "No data",
    Fault = "Sensor error",
    Off = "Off",
});
choices!(Supply {
    Charging = "Charging",
    Full = "Charged",
    Battery = "On battery",
});

impl Choice for Link {
    const ALL: &'static [(Self, &'static str)] = &[
        (Self::Online(Some(4)), "Online, strong"),
        (Self::Online(Some(3)), "Online, good"),
        (Self::Online(Some(2)), "Online, weak"),
        (Self::Online(Some(1)), "Online, very weak"),
        (Self::Joining, "Joining"),
        (Self::NoAddress, "No IP address"),
        (Self::Offline, "Offline"),
    ];
}

impl Choice for Simulated {
    const ALL: &'static [(Self, &'static str)] = &[
        (Self::Disabled, "Not set up"),
        (Self::Idle, "Ready to check"),
        (Self::Current, "Up to date"),
        (Self::Available, "Update available"),
        (Self::Offline, "Check: no network"),
        (Self::Invalid, "Check: bad file"),
        (Self::DownloadFailed, "Download failed"),
        (Self::Ready, "Ready to install"),
        (Self::NoPower, "Install: no power"),
        (Self::NoSpace, "Install: no space"),
        (Self::Failed, "Install failed"),
        (Self::Pending, "Restart pending"),
        (Self::Trial, "Trial run"),
        (Self::RolledBack, "Rolled back"),
    ];
}

pub struct Controls {
    pub link: Link,
    pub scan: Scan,
    pub join: Join,
    pub broker: Broker,
    pub web: Web,
    pub update: Simulated,
    pub supply: Supply,
    /// Hours the clock is moved forward from the recorded day.
    pub clock: f64,
    /// The value each sensor returns to after a fault, in card order.
    pub live: [f64; KEYS.len()],
    /// The recorded time in milliseconds and the forecast clock in seconds.
    recorded: (i64, Option<i64>),
    connected: Option<String>,
    saved: Vec<String>,
    reply: Option<(Instant, Event)>,
    /// When the running update, setup or shutdown moves on.
    step: Option<Instant>,
    start: Instant,
    dir: PathBuf,
}

impl Controls {
    pub fn new(app: &mut App, state: &Value, now: Instant) -> Self {
        let controls = Self {
            link: Link::Online(Some(4)),
            scan: Scan::Networks,
            join: Join::Success,
            broker: Broker::Connected,
            web: Web::Off,
            update: Simulated::Idle,
            supply: Supply::Charging,
            clock: 0.,
            live: KEYS.map(|key| state["sensors"][key]["value"].as_f64().unwrap_or_default()),
            recorded: (
                state["now_ms"].as_i64().unwrap_or_default(),
                state["forecast"]["clock_s"].as_i64(),
            ),
            connected: Some(HOME.into()),
            saved: vec![HOME.into(), "Dacha".into()],
            reply: None,
            step: None,
            start: now,
            dir: std::env::temp_dir().join("local-air-emulator/broker"),
        };
        app.sensors.can_pm25 = true;
        app.can_shutdown = true;
        app.maintenance.firmware.simulate(controls.update);
        controls.apply_broker(app);
        controls
    }

    pub fn set_link(&mut self, app: &mut App, link: Link, now: Instant) {
        self.link = link;
        app.set_link(link, now - self.start);
        self.connected = match link {
            Link::Online(_) | Link::NoAddress => {
                Some(self.connected.take().unwrap_or_else(|| HOME.into()))
            }
            _ => None,
        };
    }

    pub fn set_broker(&mut self, app: &mut App, broker: Broker) {
        self.broker = broker;
        self.apply_broker(app);
    }

    fn apply_broker(&self, app: &mut App) {
        let connected = self.broker == Broker::Connected;
        let mqtt = match self.broker {
            Broker::Disabled => Value::Null,
            _ => json!({
                "id": "local_air_demo",
                "port": 1883,
                "connected": connected,
                "ha_discovery": true,
            }),
        };
        let health = match self.broker {
            Broker::Unavailable | Broker::Checking => json!({}),
            _ => json!({
                "simulated": false,
                "mqtt_source": "profile",
                // Later than any revision an edited profile gets here.
                "mqtt_revision": u32::MAX,
                "mqtt_profile_error": self.broker == Broker::Rejected,
                "mqtt_profile_pending": self.broker == Broker::Applying,
                "mqtt": mqtt,
            }),
        };
        app.update_mqtt(&health);
        app.connectivity.mqtt.refresh = self.broker == Broker::Checking;
    }

    pub fn set_web(&mut self, app: &mut App, web: Web) {
        self.web = web;
        app.connectivity.web.approve(false);
        app.screen.prefs.web_enabled = web != Web::Off;
        let access = &mut app.connectivity.web;
        access.failed = web == Web::Failed;
        // The panel confirms a sign-in only while the first password is set.
        access.initial = matches!(web, Web::Initial | Web::Login);
        access.address = match web {
            Web::Off | Web::NoAddress | Web::Failed => String::new(),
            _ => ADDRESS.into(),
        };
        let purpose = match web {
            Web::Login => Purpose::Login,
            Web::Install => Purpose::Install("Local Air 9.9.9".into()),
            Web::Restore => Purpose::Restore,
            _ => return,
        };
        // Nobody waits for the answer. `tick` notices that it was given.
        let (reply, _) = mpsc::channel();
        app.open_web_approval(Approval {
            purpose,
            peer: "192.168.1.30".into(),
            until: Instant::now() + Duration::from_secs(3600),
            reply,
        });
    }

    pub fn set_update(&mut self, app: &mut App, update: Simulated) {
        self.update = update;
        self.step = None;
        app.maintenance.firmware.simulate(update);
    }

    pub fn set_supply(&mut self, app: &mut App, supply: Supply) {
        self.supply = supply;
        app.update_supply(match supply {
            Supply::Charging => "Charging",
            Supply::Full => "Full",
            Supply::Battery => "Discharging",
        });
    }

    /// What the panel is told about sensor `i`.
    pub fn sensor(state: &Value, i: usize) -> Sensor {
        match state["sensors"][KEYS[i]]["status"].as_str() {
            Some("collecting") => Sensor::Live,
            Some("preparing" | "initializing") => Sensor::Warming,
            Some("stale") => Sensor::Stale,
            Some("disabled") => Sensor::Off,
            _ => Sensor::Fault,
        }
    }

    pub fn set_sensor(&self, state: &mut Value, i: usize, sensor: Sensor) {
        let key = KEYS[i];
        // Only the slow sensors count their warm-up down on the card.
        let (status, remaining, startup) = match sensor {
            Sensor::Live => ("collecting", 0, None),
            Sensor::Stale => ("stale", 0, None),
            Sensor::Fault => ("abnormal", 0, None),
            Sensor::Off => ("disabled", 0, None),
            Sensor::Warming if key == "tvoc" => ("initializing", 5_400_000, Some(14_400_000)),
            Sensor::Warming if key == "co2" => ("initializing", 180_000, Some(300_000)),
            Sensor::Warming => ("preparing", 0, None),
        };
        let value = if sensor == Sensor::Live {
            json!(self.live[i])
        } else {
            Value::Null
        };
        let entry = &mut state["sensors"][key];
        entry["status"] = status.into();
        entry["powered"] = (sensor != Sensor::Off).into();
        entry["raw"] = value.clone();
        entry["value"] = value;
        entry["remaining_ms"] = remaining.into();
        entry["startup_ms"] = startup.map_or(Value::Null, Value::from);
    }

    /// Move the clock forward from the recorded day, or take it away.
    pub fn set_clock(&mut self, state: &mut Value, hours: f64, available: bool) {
        self.clock = hours;
        let shift = (hours * 3600.).round() as i64;
        state["now_ms"] = (self.recorded.0 + shift * 1000).into();
        if let Some(clock) = self.recorded.1 {
            state["forecast"]["clock_s"] = (clock + shift).into();
        }
        state["clock_available"] = available.into();
    }

    /// Offer the USB installation, as on a device started from the installer.
    pub fn offer_install(app: &mut App) {
        app.maintenance.installation.phase = installation::Phase::Offer;
        app.navigation.page = Page::Sensors;
    }

    fn networks(&self) -> Vec<Network> {
        let network = |ssid: &str, signal| {
            let connected = self.connected.as_deref() == Some(ssid);
            Network {
                ssid: ssid.into(),
                signal,
                security: Security::Wpa2,
                saved: self.saved.iter().any(|s| s == ssid),
                connected,
                no_address: connected && self.link == Link::NoAddress,
                away: signal == 0,
                ..Default::default()
            }
        };
        let mut networks = vec![
            network(HOME, 4),
            network("Neighbour", 2),
            network("Cafe", 1),
        ];
        if self.saved.iter().any(|s| s == "Dacha") {
            networks.push(network("Dacha", 0));
        }
        networks
    }

    fn answer(&mut self, command: Command) -> Event {
        match command {
            Command::Scan => match self.scan {
                Scan::Networks => Event::Networks(self.networks()),
                Scan::Nothing => Event::Networks(Vec::new()),
                Scan::Failure => Event::Error(Failure::Unavailable),
            },
            Command::Connect { ssid, .. } | Command::Saved { ssid } => match self.join {
                Join::Success => {
                    if !self.saved.contains(&ssid) {
                        self.saved.push(ssid.clone());
                    }
                    self.connected = Some(ssid);
                    Event::Connected
                }
                Join::Password => Event::Error(Failure::Password),
                Join::Timeout => Event::Error(Failure::Timeout),
            },
            Command::Forget { ssid } => {
                self.saved.retain(|s| *s != ssid);
                if self.connected.as_ref() == Some(&ssid) {
                    self.connected = None;
                }
                Event::Forgotten
            }
        }
    }

    /// Answer what the interface asked for since the last call. True when
    /// the picture may have changed.
    pub fn tick(&mut self, app: &mut App, now: Instant) -> bool {
        let mut changed = app.set_link(self.link, now - self.start);
        if let Some(command) = app.connectivity.wifi.take_request() {
            let event = self.answer(command);
            self.reply = Some((now + WORK, event));
        }
        if self.reply.as_ref().is_some_and(|(at, _)| now >= *at) {
            if let Some((_, event)) = self.reply.take() {
                match event {
                    Event::Connected => self.link = Link::Online(Some(4)),
                    Event::Forgotten if self.connected.is_none() => self.link = Link::Offline,
                    _ => {}
                }
                app.wifi_reply(event);
                changed = true;
            }
        }
        // The page asks again each time it opens.
        if app.connectivity.mqtt.refresh && self.broker != Broker::Checking {
            self.apply_broker(app);
            changed = true;
        }
        if std::fs::create_dir_all(&self.dir).is_ok() {
            changed |= app.broker_io(&self.dir);
        }
        let on = app.screen.prefs.web_enabled;
        let asks = matches!(self.web, Web::Login | Web::Install | Web::Restore);
        if on != (self.web != Web::Off) || (asks && app.connectivity.web.pending.is_none()) {
            self.set_web(app, if on { Web::On } else { Web::Off });
            changed = true;
        }
        // A confirmed reset ends in the first setup, without touching a file.
        if std::mem::take(&mut app.maintenance.reset_pending) {
            app.begin_guide();
            changed = true;
        }
        changed | self.advance(app, now)
    }

    /// Finish the work a button started once it has been shown for a while.
    fn advance(&mut self, app: &mut App, now: Instant) -> bool {
        use installation::Phase;
        let next = app.maintenance.firmware.simulated_next();
        let install = match app.maintenance.installation.phase {
            Phase::Installing => Some(Phase::Done),
            Phase::Returning | Phase::Restoring => Some(Phase::Hidden),
            _ => None,
        };
        let off = matches!(app.power, Power::Requested | Power::Waiting);
        if next.is_none() && install.is_none() && !off {
            self.step = None;
            return false;
        }
        if now < *self.step.get_or_insert(now + WORK) {
            return false;
        }
        self.step = None;
        if let Some(update) = next {
            self.set_update(app, update);
        }
        if let Some(phase) = install {
            app.maintenance.installation.phase = phase;
        }
        if off {
            app.power = Power::Closed;
            app.screen.mode = air_display::screen::Mode::Off;
        }
        true
    }
}

#[cfg(test)]
mod tests;
