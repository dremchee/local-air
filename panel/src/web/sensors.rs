//! Sensor edits use the LCD profile. Only the LCD can confirm a sensor write.
use super::{panel, settings::Reply};
use crate::{
    app::App,
    locale::Key,
    nav::Page,
    offset::{
        calibration::{self, Shown},
        tvoc_reset, View,
    },
    settings::pm25,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Sensors {
    pm25: bool,
    night: bool,
    interval: usize,
    own_night: bool,
    from: u16,
    to: u16,
    abc: Option<bool>,
    hidden_cards: [bool; crate::KEYS.len()],
    offsets: [air_offsets::Adjustment; crate::KEYS.len()],
}
impl Sensors {
    pub fn read(nav: &App) -> Self {
        let p = &nav.screen.prefs;
        Self {
            pm25: p.pm25.enabled,
            night: p.pm25.measuring_at_night(),
            interval: (0..pm25::CHOICES.len())
                .find(|&i| pm25::chosen(p, i))
                .unwrap_or_default(),
            own_night: p.pm25.own_night,
            from: p.pm25.from,
            to: p.pm25.to,
            abc: nav.editors.offset.co2.and_then(|service| service.abc(p)),
            hidden_cards: p.hidden_cards,
            offsets: p.offsets.0,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    before: Sensors,
    after: Sensors,
}
pub(super) fn apply(nav: &mut App, body: &[u8], save: &mut impl FnMut(&mut App) -> bool) -> Reply {
    let Edit { before, after } = serde_json::from_slice(body).map_err(|_| 422u16)?;
    if before != Sensors::read(nav)
        || matches!(
            nav.navigation.page,
            Page::Offset(_)
                | Page::Pm25
                | Page::Pm25Time(_)
                | Page::Pm25Interval
                | Page::Pm25Window
        )
    {
        return Err(409);
    }
    let mut p = nav.screen.prefs;
    if after.pm25 && !p.pm25.enabled && !nav.sensors.can_pm25 {
        return Err(409);
    }
    if after.interval >= pm25::CHOICES.len() || after.from >= 1440 || after.to >= 1440 {
        return Err(422);
    }
    if after.abc != before.abc {
        if before.abc.is_none() || after.abc.is_none() {
            return Err(422);
        }
        p.co2_abc = after.abc;
    }
    p.pm25.set_enabled(after.pm25);
    if before.interval != after.interval {
        pm25::choose(&mut p, after.interval);
    }
    if p.pm25.measuring_at_night() != after.night {
        p.pm25.toggle_night();
    }
    p.pm25.own_night = after.own_night;
    p.pm25.from = after.from;
    p.pm25.to = after.to;
    p.offsets.0 = after.offsets;
    if after.hidden_cards != before.hidden_cards {
        if matches!(nav.navigation.page, Page::History | Page::Legend) {
            return Err(409);
        }
        p.hidden_cards = after.hidden_cards;
        p.card = if p.hidden_cards[nav.navigation.selected] {
            p.hidden_cards.iter().position(|&h| !h).ok_or(422u16)?
        } else {
            nav.navigation.selected
        };
    }
    panel::commit(nav, p, save)?;
    if after.hidden_cards != before.hidden_cards {
        nav.navigation.selected = p.card;
    }
    Ok(json!({"sensors":Sensors::read(nav)}))
}

pub(super) fn status(nav: &App) -> Value {
    let p = &nav.screen.prefs;
    let locale = p.locale;
    let editor = &nav.editors.offset;
    let co2 = editor
        .co2
        .map(|service| match calibration::shown(p, service) {
            Shown::Idle => service.label(locale, Key::Co2CalibrationAbout),
            Shown::Starting => locale.text(Key::Pm25Starting).into(),
            Shown::Waiting(ms) | Shown::Applying(ms) => {
                let key = if matches!(calibration::shown(p, service), Shown::Waiting(_)) {
                    Key::Co2CalibrationIn
                } else {
                    Key::Co2CalibrationApplying
                };
                format!(
                    "{} · {}",
                    locale.text(key),
                    crate::app::measurements::countdown(ms)
                )
            }
            Shown::Done => service.label(locale, Key::Co2CalibrationDone),
            Shown::Failed(key) => locale.text(key).into(),
        });
    let tvoc = editor.tvoc.map(|run| {
        if editor.tvoc_warming {
            locale.text(Key::TvocStarting)
        } else if tvoc_reset::starting(p, run) {
            locale.text(Key::Pm25Starting)
        } else {
            locale.text(Key::TvocResetWarning)
        }
    });
    json!({"co2":co2,"tvoc":tvoc})
}

pub(super) fn open(nav: &mut App, body: &[u8]) -> Reply {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        sensor: String,
    }
    let Request { sensor } = serde_json::from_slice(body).map_err(|_| 422u16)?;
    let view = match sensor.as_str() {
        "co2" if nav.editors.offset.co2.is_some() => View::ResetCo2,
        "tvoc" if nav.editors.offset.tvoc.is_some() => View::ResetTvoc,
        "co2" | "tvoc" => return Err(409),
        _ => return Err(422),
    };
    if !(nav.navigation.page.is_home()
        || matches!(
            nav.navigation.page,
            Page::Menu | Page::Web | Page::Offset(View::Sensors | View::Reset)
        ))
        || nav.connectivity.web.pending.is_some()
        || nav.connectivity.wifi.busy()
    {
        return Err(409);
    }
    nav.screen.wake(nav.navigation.motion.now);
    nav.reply_page(Page::Offset(view), false);
    Ok(panel::info(nav))
}
