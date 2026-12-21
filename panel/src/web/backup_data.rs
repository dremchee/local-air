//! LCD-side adapter for the authenticated backup requests.
use super::{panel, settings::Reply};
use crate::{
    app::preferences::Preferences,
    nav::{Navigation, Page},
    services::backup::Settings,
};
use serde_json::{json, Value};

// The LCD thread handles only the small settings object.
pub(crate) fn snapshot(nav: &Navigation) -> Reply {
    let mut prefs = nav.screen.prefs;
    prefs.pm25.enabled = nav.pm25_opt_in();
    serde_json::to_value(Settings::from(prefs)).map_err(|_| 500)
}

fn target(nav: &Navigation, body: &[u8]) -> Result<Preferences, u16> {
    panel::ready(nav)?;
    if !(nav.page.is_home() || matches!(nav.page, Page::Menu | Page::Web)) {
        return Err(409);
    }
    let settings: Settings = serde_json::from_slice(body).map_err(|_| 422u16)?;
    settings.check()?;
    let mut prev = nav.screen.prefs;
    prev.pm25.enabled = nav.pm25_opt_in();
    let mut next = settings.restored(prev);
    if next.locale.chinese() && !nav.cjk {
        return Err(422);
    }
    if !nav.can_pm25 {
        if next.pm25.enabled != nav.pm25_opt_in() {
            return Err(409);
        }
        next.pm25.enabled = nav.screen.prefs.pm25.enabled;
    }
    Ok(next)
}

pub(crate) fn check(nav: &Navigation, body: &[u8]) -> Reply {
    target(nav, body).map(|_| Value::Null)
}

pub(crate) fn apply(
    nav: &mut Navigation,
    body: &[u8],
    save: &mut impl FnMut(&mut Navigation) -> bool,
) -> Reply {
    let next = target(nav, body)?;
    panel::commit(nav, next, save)?;
    Ok(json!({"restored":true}))
}
