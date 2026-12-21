//! Apply browser edits on the LCD thread, using the same profile and workers.
use super::settings::Reply;
use crate::{
    datetime::{Choice, ZONES},
    locale::{Key, Locale},
    nav::{Navigation, Page},
    screen::{Mode, Preferences},
    system::Power,
    update::State,
    wifi::{Command, Failure, Security},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Regional {
    locale: Locale,
    location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place: Option<(u32, String)>,
    zone: String,
    h24: bool,
    automatic: bool,
    correction: i64,
}
impl From<Preferences> for Regional {
    fn from(p: Preferences) -> Self {
        Self {
            locale: p.locale,
            location: p.location.key().map(str::to_owned),
            place: p
                .location
                .place_id()
                .map(|id| (id, p.location.label(p.locale).to_owned())),
            zone: ZONES[p.clock.zone as usize].0.to_owned(),
            h24: p.clock.h24,
            automatic: p.clock.automatic,
            correction: p.correction,
        }
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Sensors {
    pm25: bool,
    offsets: [air_offsets::Adjustment; 5],
}
impl From<Preferences> for Sensors {
    fn from(p: Preferences) -> Self {
        Self {
            pm25: p.pm25_enabled,
            offsets: p.offsets.0,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit<T> {
    before: T,
    after: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reset {
    confirm: bool,
    forget_wifi: bool,
    display: super::settings::Display,
    regional: Regional,
    sensors: Sensors,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegionEdit {
    before: Regional,
    after: Regional,
    local: Option<[u16; 5]>,
    #[serde(default)]
    second: bool,
}

fn instant(
    clock: crate::datetime::Clock,
    [year, month, day, hour, minute]: [u16; 5],
    second: bool,
) -> Option<i64> {
    let date = time::Date::from_calendar_date(
        i32::from(year),
        time::Month::try_from(u8::try_from(month).ok()?).ok()?,
        u8::try_from(day).ok()?,
    )
    .ok()?;
    let local = date
        .with_hms(u8::try_from(hour).ok()?, u8::try_from(minute).ok()?, 0)
        .ok()?;
    let utc = match clock.resolve(local)? {
        Choice::Single(t) => t,
        Choice::Fold {
            first,
            second: later,
        } => {
            if second {
                later
            } else {
                first
            }
        }
        Choice::Gap => return None,
    };
    (1_577_836_800..4_102_444_800).contains(&utc).then_some(utc)
}

pub(super) fn ready(nav: &Navigation) -> Result<(), u16> {
    if nav.touching()
        || nav.reset_pending
        || nav.screen.save_error
        || nav.screen.prefs.setup_pending
        || nav.power != Power::Closed
        || nav.datetime.recovering()
        || nav.datetime.pending.is_some()
        || matches!(nav.page, Page::Reset(_))
    {
        Err(409)
    } else {
        Ok(())
    }
}

pub(super) fn commit(
    nav: &mut Navigation,
    p: Preferences,
    save: &mut impl FnMut(&mut Navigation) -> bool,
) -> Result<(), u16> {
    if !p.valid() {
        return Err(422);
    }
    let prev = nav.screen.prefs;
    nav.screen.prefs = p;
    if !save(nav) {
        nav.screen.prefs = prev;
        return Err(500);
    }
    if prev.locale != p.locale {
        nav.english_input = false;
    }
    Ok(())
}

pub(super) fn info(nav: &Navigation) -> Value {
    let p = nav.screen.prefs;
    let locale = p.locale;
    let t = |key| locale.text(key);
    let languages: Vec<_> = Locale::ALL
        .into_iter()
        .filter(|l| nav.cjk || !l.chinese())
        .map(|l| (l, l.name()))
        .collect();
    let check = match nav.update.state() {
        State::Unavailable => Key::CheckUnavailable,
        State::Idle => Key::CheckFiles,
        State::Checking => Key::MqttChecking,
        State::Passed => Key::FilesValid,
        State::Failed => Key::CheckFailed,
    };
    let local = nav.screen.source_utc().map(|_| {
        let d = p.clock.local(nav.screen.unix);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            d.year(),
            u8::from(d.month()),
            d.day(),
            d.hour(),
            d.minute()
        )
    });
    let networks:Vec<_>=nav.wifi.networks.iter().map(|n| json!({"ssid":n.ssid,"signal":n.signal,"security":n.security,"label":n.security.label(locale),"saved":n.saved,"away":n.away,"connected":n.connected,"supported":n.security.supported()})).collect();
    let failure = nav.wifi.failure.map(|e| {
        t(match e {
            Failure::Password => Key::IncorrectPassword,
            Failure::Timeout => Key::ConnectionTimeout,
            Failure::Unavailable => Key::WifiUnavailable,
            Failure::Unsupported => Key::UnsupportedSecurity,
            Failure::Forget => Key::ForgetNetworkFailed,
            Failure::Connection => Key::ConnectionFailed,
        })
    });
    json!({"locale":locale,"languages":languages,"local":local,"pm25":nav.can_pm25,"samples":nav.about.web_samples(),
        "about":nav.about.rows(locale,crate::about::APP),"panelVersion":env!("CARGO_PKG_VERSION"),"versions":nav.update.ids(),"trial":nav.update.trial(),
        "recover":nav.screen.clock_unavailable && nav.datetime.recovery_minimum().is_some(),"check":t(check),"canCheck":!matches!(nav.update.state(),State::Unavailable|State::Checking),
        "checking":nav.update.state()==State::Checking,
        "report":nav.mqtt_report.label().filter(|key| *key != Key::MqttReport).map(t),"sending":nav.mqtt_report.busy(),
        "networks":networks,"wifiBusy":nav.wifi.busy(),"wifiError":failure,"readOnly":nav.wifi.read_only})
}

pub(super) fn handle(
    route: &str,
    body: &[u8],
    nav: &mut Navigation,
    dir: &std::path::Path,
    save: &mut impl FnMut(&mut Navigation) -> bool,
) -> Reply {
    if route == "/api/info" {
        nav.update.poll();
        return Ok(info(nav));
    }
    ready(nav)?;
    let mut p = nav.screen.prefs;
    match route {
        "/api/stop" => {
            let input: Value = serde_json::from_slice(body).map_err(|_| 422u16)?;
            if input != json!({"confirm":true}) {
                return Err(422);
            }
            p.web_enabled = false;
            commit(nav, p, save)?;
            Ok(json!({}))
        }
        "/api/sensors" => {
            let edit: Edit<Sensors> = serde_json::from_slice(body).map_err(|_| 422u16)?;
            if edit.before != Sensors::from(p) || matches!(nav.page, Page::Offset(_) | Page::Pm25) {
                return Err(409);
            }
            let after = edit.after;
            if p.pm25_enabled != after.pm25 {
                if !nav.can_pm25 {
                    return Err(409);
                }
                p.pm25_enabled = after.pm25;
                if after.pm25 {
                    p.pm25_run = p.pm25_run.wrapping_add(1);
                }
            }
            p.offsets.0 = after.offsets;
            commit(nav, p, save)?;
            Ok(json!({"sensors":Sensors::from(p)}))
        }
        "/api/regional" => {
            let edit: RegionEdit = serde_json::from_slice(body).map_err(|_| 422u16)?;
            if edit.before != Regional::from(p)
                || matches!(
                    nav.page,
                    Page::DateTime(_)
                        | Page::Location(_)
                        | Page::Weather(_)
                        | Page::NightTime(_)
                        | Page::Pm25Time(_)
                        | Page::PackageTime(..)
                        | Page::Language
                )
            {
                return Err(409);
            }
            let r = edit.after;
            if (r.locale.chinese() && !nav.cjk) || r.correction != p.correction {
                return Err(422);
            }
            p.locale = r.locale;
            // Only a city already chosen on the LCD can be carried through a web edit.
            // A catalogue entry can share its time zone but represent a different place.
            if r.place.is_some() {
                if r.place != edit.before.place || r.location != edit.before.location {
                    return Err(422);
                }
            } else if r.location != edit.before.location || edit.before.place.is_some() {
                p.location =
                    crate::location::Selection::from_key(r.location.as_deref().unwrap_or(""));
                if p.location.key() != r.location.as_deref() {
                    return Err(422);
                }
            }
            let idx = ZONES.iter().position(|z| z.0 == r.zone).ok_or(422u16)?;
            p.clock.select(idx);
            p.clock.h24 = r.h24;
            p.clock.automatic = r.automatic;
            let source = nav.screen.source_utc();
            if p.clock.automatic {
                p.correction = 0;
            }
            if let Some(fields) = edit.local {
                if source.is_none() {
                    if nav.web.pending.is_some()
                        || !nav.screen.clock_unavailable
                        || p != nav.screen.prefs
                        || !(nav.page.is_home() || matches!(nav.page, Page::Menu | Page::Web))
                    {
                        return Err(409);
                    }
                    let utc = instant(p.clock, fields, edit.second).ok_or(422u16)?;
                    if !nav.datetime.review_recovery(p.clock, utc) {
                        return Err(422);
                    }
                    nav.screen.wake(nav.motion.now);
                    nav.page = Page::DateTime(crate::datetime::View::Review);
                    return Ok(json!({"regional":Regional::from(p),"review":true}));
                }
                if p.clock.automatic {
                    return Err(422);
                }
                let utc = instant(p.clock, fields, edit.second).ok_or(422u16)?;
                p.correction = utc - source.ok_or(409u16)?;
            }
            commit(nav, p, save)?;
            if let Some(raw) = source {
                nav.sync_display_time(Some(raw));
            }
            Ok(
                json!({"regional":Regional::from(p),"info":info(nav),"weather":super::weather::public(nav)}),
            )
        }
        "/api/verify" => {
            nav.update.start();
            Ok(info(nav))
        }
        "/api/report" => {
            let h: Value = serde_json::from_slice(body).map_err(|_| 422u16)?;
            if nav.mqtt_pending_revision.is_some() || nav.mqtt_report.busy() {
                return Err(409);
            }
            nav.mqtt_report
                .update(&crate::mqtt_panel::Status::parse(&h, false), &h);
            nav.mqtt_report.begin();
            if !nav.mqtt_report.submit() {
                return Err(409);
            }
            Ok(info(nav))
        }
        "/api/preview" => {
            if nav.wifi.busy() || nav.web.pending.is_some() {
                return Err(409);
            }
            nav.screen.mode = Mode::Saver;
            Ok(info(nav))
        }
        "/api/reset" => {
            let input: Reset = serde_json::from_slice(body).map_err(|_| 422u16)?;
            if !input.confirm || !input.forget_wifi {
                return Err(422);
            }
            if !(nav.page.is_home()
                || matches!(
                    nav.page,
                    Page::Web | Page::Menu | Page::Wifi(crate::wifi::View::List)
                ))
                || nav.web.pending.is_some()
                || nav.wifi.busy()
                || input.display != super::settings::Display::from(p)
                || input.regional != Regional::from(p)
                || input.sensors != Sensors::from(p)
            {
                return Err(409);
            }
            nav.reset_settings(dir, |nav| {
                if save(nav) {
                    Ok(())
                } else {
                    Err("settings save failed".into())
                }
            })
            .map_err(|e| {
                if crate::app::reset::busy(e.as_ref()) {
                    503u16
                } else {
                    500
                }
            })?;
            Ok(json!({}))
        }
        "/api/wifi" => wifi(body, nav),
        _ => Err(404),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WifiEdit {
    action: String,
    #[serde(default)]
    ssid: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    security: Security,
    #[serde(default)]
    hidden: bool,
}

fn wifi(body: &[u8], nav: &mut Navigation) -> Reply {
    let e: WifiEdit = serde_json::from_slice(body).map_err(|_| 422u16)?;
    if nav.wifi.busy()
        || nav.web.pending.is_some()
        || !(nav.page.is_home()
            || matches!(
                nav.page,
                Page::Web
                    | Page::Menu
                    | Page::Wifi(crate::wifi::View::List | crate::wifi::View::Error)
            ))
    {
        return Err(409);
    }
    if e.action != "scan" && nav.wifi.read_only {
        return Err(409);
    }
    let saved = nav
        .wifi
        .networks
        .iter()
        .any(|n| n.ssid == e.ssid && n.saved);
    let cmd = match e.action.as_str() {
        "scan" => Command::Scan,
        "forget" if saved => Command::Forget { ssid: e.ssid },
        "saved" if saved => Command::Saved { ssid: e.ssid },
        "connect" => {
            if !(1..=32).contains(&e.ssid.len())
                || e.ssid.chars().any(char::is_control)
                || !e.security.supported()
                || !(e.hidden
                    || nav
                        .wifi
                        .networks
                        .iter()
                        .any(|n| n.ssid == e.ssid && n.security == e.security))
                || !(if e.security == Security::Open {
                    e.password.is_empty()
                } else {
                    ((8..=63).contains(&e.password.len())
                        && e.password.bytes().all(|b| (32..=126).contains(&b)))
                        || (e.password.len() == 64
                            && e.password.bytes().all(|b| b.is_ascii_hexdigit()))
                })
            {
                return Err(422);
            }
            Command::Connect {
                ssid: e.ssid,
                password: e.password,
                security: e.security,
                hidden: e.hidden,
            }
        }
        _ => return Err(422),
    };
    if matches!(cmd, Command::Scan) {
        nav.wifi.scan_for_web();
    } else {
        nav.screen.wake(nav.motion.now);
        nav.page = Page::Wifi(crate::wifi::View::List);
        nav.wifi.send(cmd);
    }
    Ok(info(nav))
}
