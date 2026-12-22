//! The monitor on USB: the way to it, what it says and its readings.
use super::{project::Action, *};

const ROW: f32 = 34.;

/// The group of the Device tab. Returns its height.
pub(super) fn group(ui: &Ui, view: &mut View, info: project::Info, top: f32) -> f32 {
    if !view.group(ui, top + 39., "Monitor over USB", NAME) {
        return FOLDED;
    }
    let mut y = top + 45.;
    let Some(monitor) = info.monitor else {
        y += ROW + 6.;
        if link(ui, LEFT, y, "Connect", NAME) {
            view.action = Some(Action::Connect);
        }
        return y + 24. - top;
    };
    if monitor.facts.is_empty() {
        y += ROW;
        text(ui, LEFT, y, "No monitor answers", LABEL);
    }
    for (name, value) in &monitor.facts {
        y += ROW;
        text(ui, LEFT, y, name, LABEL);
        text_right(ui, RIGHT, y, value, TEXT);
        divider(ui, y + 12., FAINT);
    }
    y += ROW + 6.;
    if link(ui, LEFT, y, "Disconnect", NAME) {
        view.action = Some(Action::Disconnect);
    }
    if monitor.addon && link(ui, 130., y, "Remove add-on", NAME) {
        view.action = Some(Action::Remove);
    }
    y + 24. - top
}

/// The Sensors tab while the monitor measures.
pub(super) fn readings(ui: &mut Ui, app: &App) {
    let top = ui.max_rect().top();
    let mut y = top + 39.;
    text(ui, LEFT, y, "Measured by the monitor", NAME);
    y += 16.;
    for (i, (_, value, unit)) in app.readings().enumerate() {
        let name = match KEYS[i] {
            "pm25" => "PM2.5",
            "tvoc" => "tVOC",
            "co2" => "CO₂",
            "humidity" => "Humidity",
            _ => "Temperature",
        };
        let value = format!("{} {unit}", value.unwrap_or("--"));
        y += ROW + 4.;
        text(ui, LEFT, y, name, LABEL);
        text_right(ui, RIGHT, y, &value, TEXT);
        divider(ui, y + 14., FAINT);
    }
    fill(ui, y + 24. - top);
}
