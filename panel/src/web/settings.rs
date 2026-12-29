use crate::{
    app::mqtt::SaveError, app::preferences::Preferences, app::App, nav::Page, units::Units,
};
use mqtt_profile::{Format, Profile};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{net::Ipv4Addr, path::Path, sync::mpsc, time::Instant};

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Display {
    // An add-on has no built-in style. Leave it selected until the user picks one.
    saver: Option<u8>,
    #[serde(default)]
    saver_options: crate::screen::options::Options,
    #[serde(default)]
    hidden_cards: [bool; crate::KEYS.len()],
    night: bool,
    from: u16,
    to: u16,
    wrap: bool,
    effect: usize,
    automatic: bool,
    manual: u16,
    percent: bool,
    saver_min: u32,
    adapter_min: u32,
    battery_min: u32,
    units: Units,
}
impl From<Preferences> for Display {
    fn from(p: Preferences) -> Self {
        Self {
            saver: (!p.addon_saver).then(|| p.saver_kind()),
            saver_options: p.saver_options,
            hidden_cards: p.hidden_cards,
            night: p.night,
            from: p.from,
            to: p.to,
            wrap: p.wrap,
            effect: crate::screen::EFFECTS
                .iter()
                .position(|&e| e == p.effect)
                .unwrap_or_default(),
            automatic: p.automatic,
            manual: p.manual,
            percent: p.percent,
            saver_min: p.saver_min,
            adapter_min: p.adapter_min,
            battery_min: p.battery_min,
            units: p.units,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    before: Display,
    after: Display,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Broker {
    revision: String,
    enabled: bool,
    host: Ipv4Addr,
    port: u16,
    suffix: String,
    format: Format,
    discovery: bool,
    username: String,
    password: Option<String>,
}
fn public(p: &Profile) -> Value {
    json!({"revision":p.revision.to_string(),"enabled":p.enabled,"host":p.host,"port":p.port,
        "suffix":p.suffix,"format":p.format,"discovery":p.discovery,
        "username":p.username,"has_password":!p.password.is_empty()})
}

pub(super) type Reply = Result<Value, u16>;
pub(super) struct Request {
    pub permit: super::auth::Permit,
    pub route: String,
    pub body: Vec<u8>,
    pub deadline: Instant,
    pub reply: mpsc::Sender<Reply>,
}
impl Request {
    pub(super) fn apply(
        self,
        nav: &mut App,
        dir: &Path,
        save: &mut impl FnMut(&mut App) -> bool,
    ) -> bool {
        let now = Instant::now();
        if !self.permit.valid(now) {
            let _ = self.reply.send(Err(401));
            return false;
        }
        if now >= self.deadline {
            return false;
        }
        let changed = !matches!(
            self.route.as_str(),
            "/api/settings"
                | "/api/info"
                | "/api/samples"
                | "/api/forecast"
                | "/api/resources"
                | "/api/resources/processes"
                | "backup.snapshot"
                | "backup.check"
        );
        let result = handle(&self.route, &self.body, nav, dir, save);
        let _ = self.reply.send(result);
        changed
    }
}
fn handle(
    route: &str,
    body: &[u8],
    nav: &mut App,
    dir: &Path,
    save: &mut impl FnMut(&mut App) -> bool,
) -> Reply {
    match route {
        "backup.snapshot" => super::backups::snapshot(nav),
        "backup.check" => super::backups::check(nav, body),
        "backup.apply" => super::backups::apply(nav, body, save),
        "/api/weather" => super::weather::start(nav, body),
        "/api/weather/result" => super::weather::result(nav, dir, body),
        "/api/time" => super::time::apply(dir, body),
        "/api/forecast" => Ok(super::weather::forecast(nav)),
        "/api/resources" | "/api/resources/processes" => {
            Ok(super::panel::resources(nav, route.ends_with("/processes")))
        }
        "/api/samples" => Ok(json!({
            "calibration": super::sensors::status(nav), "locale": nav.screen.prefs.locale, "samples": nav.about.web_samples(),
            "readings": nav.about.readings.public(nav)
        })),
        "/api/settings" => {
            let profile = Profile::load(dir).ok();
            Ok(
                json!({"weather":super::weather::public(nav),"mqtt":profile.as_ref().map(public),"display":Display::from(nav.screen.prefs),
                "regional":super::panel::Regional::from(nav.screen.prefs),
                "sensors":super::sensors::Sensors::read(nav),
                "time":super::time::public(dir),
                "info":super::panel::info(nav)}),
            )
        }
        "/api/mqtt" => {
            if matches!(nav.navigation.page, Page::Broker(_)) || nav.connectivity.mqtt.cli {
                return Err(409);
            }
            let b: Broker = serde_json::from_slice(body).map_err(|_| 422u16)?;
            let old = Profile::load(dir).map_err(|_| 500u16)?;
            if b.revision != old.revision.to_string() {
                return Err(409);
            }
            // Never forward an existing secret to a different endpoint or identity.
            let password = match b.password {
                Some(password) => password,
                None if b.host == old.host && b.port == old.port && b.username == old.username => {
                    old.password.clone()
                }
                None => return Err(422),
            };
            let draft = Profile {
                revision: old.revision,
                enabled: b.enabled,
                host: b.host,
                port: b.port,
                suffix: b.suffix,
                format: b.format,
                discovery: b.discovery,
                username: b.username,
                password,
            };
            let (next, synced) = nav
                .connectivity
                .mqtt
                .save_profile(dir, &old, draft, Profile::save_if_unchanged)
                .map_err(|error| match error {
                    SaveError::InvalidAuth | SaveError::Invalid => 422u16,
                    SaveError::Conflict => 409,
                    SaveError::Storage => 500,
                })?;
            let synced = synced
                || (next.revision != old.revision
                    && nav.connectivity.mqtt.confirm_profile(dir, &next));
            Ok(json!({"mqtt":public(&next),"synced":synced}))
        }
        "/api/display" => {
            let edit: Edit = serde_json::from_slice(body).map_err(|_| 422u16)?;
            super::panel::ready(nav)?;
            if matches!(
                nav.navigation.page,
                Page::NightTime(_)
                    | Page::Pm25Time(_)
                    | Page::Offset(_)
                    | Page::Units(_)
                    | Page::Navigation
            ) || edit.before != Display::from(nav.screen.prefs)
            {
                return Err(409);
            }
            let prev = nav.screen.prefs;
            let mut p = prev;
            let d = edit.after;
            if d.saver != edit.before.saver {
                p.select_saver(d.saver.ok_or(422u16)?);
            }
            // An existing reading can be hidden on the LCD. Keep it until
            // explicitly changed, but never offer a hidden card as a new choice.
            if d.hidden_cards != prev.hidden_cards
                || (d.saver_options.reading != prev.saver_options.reading
                    && d.saver_options.reading != d.saver_options.visible_reading(&prev))
            {
                return Err(422);
            }
            p.saver_options = d.saver_options;
            p.wrap = d.wrap;
            p.effect = *crate::screen::EFFECTS.get(d.effect).ok_or(422u16)?;
            p.night = d.night;
            p.from = d.from;
            p.to = d.to;
            p.automatic = d.automatic;
            p.manual = d.manual;
            p.percent = d.percent;
            p.saver_min = d.saver_min;
            p.adapter_min = d.adapter_min;
            p.battery_min = d.battery_min;
            p.units = d.units;
            super::panel::commit(nav, p, save)?;
            Ok(json!({"display":Display::from(p)}))
        }
        _ => super::panel::handle(route, body, nav, dir, save),
    }
}
