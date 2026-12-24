//! The monitor on USB: the way to it, what it says and its readings.
use super::{project::Action, *};

/// A fact of the monitor, closer than a control.
const FACT: f32 = 40.;
/// The width of the link that removes an add-on.
const REMOVE: f32 = 56.;

/// The group of the Device tab. Returns its height.
pub(super) fn group(ui: &Ui, view: &mut View, info: project::Info, top: f32) -> f32 {
    if !view.group(ui, title(top), "Monitor over USB", NAME) {
        return HEAD;
    }
    let mut y = top + HEAD;
    let Some(monitor) = info.monitor else {
        let at = row(ui, &mut y, true);
        if link(ui, LEFT, at, "Connect", NAME) {
            view.action = Some(Action::Connect);
        }
        return y - top;
    };
    if monitor.facts.is_empty() {
        let at = row(ui, &mut y, true);
        text(ui, LEFT, at, "No monitor answers", LABEL);
    }
    for (i, (name, value)) in monitor.facts.iter().enumerate() {
        if i > 0 {
            separator(ui, y);
        }
        let at = y + FACT / 2. + BASE;
        y += FACT;
        text(ui, LEFT, at, name, LABEL);
        text_right(ui, RIGHT, at, value, TEXT);
    }
    for (i, (_, name)) in monitor.addons.iter().enumerate() {
        separator(ui, y);
        let at = row(ui, &mut y, false);
        text(ui, LEFT, at, name, LABEL);
        if link(ui, RIGHT - REMOVE, at, "Remove", NAME) {
            view.action = Some(Action::Remove(i));
        }
    }
    let at = row(ui, &mut y, false);
    if link(ui, LEFT, at, "Disconnect", NAME) {
        view.action = Some(Action::Disconnect);
    }
    y - top
}

/// The Sensors tab while the monitor measures.
pub(super) fn readings(ui: &mut Ui, app: &App) {
    let top = ui.max_rect().top();
    text(ui, LEFT, title(top), "Measured by the monitor", NAME);
    let mut y = top + HEAD;
    separator(ui, y);
    for (i, (_, value, unit)) in app.readings().enumerate() {
        let name = match KEYS[i] {
            "pm25" => "PM2.5",
            "tvoc" => "tVOC",
            "co2" => "CO₂",
            "humidity" => "Humidity",
            _ => "Temperature",
        };
        let at = row(ui, &mut y, i == 0);
        text(ui, LEFT, at, name, LABEL);
        text_right(
            ui,
            RIGHT,
            at,
            &format!("{} {unit}", value.unwrap_or("--")),
            TEXT,
        );
    }
    fill(ui, y - top);
}
