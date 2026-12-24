//! The monitor on USB: the way to it, what it says and its readings.
use super::{project::Action, *};

/// A fact of the monitor, closer than a control.
const FACT: f32 = 40.;
/// The width of the button that removes an add-on.
const REMOVE: f32 = 80.;

/// The group of the Device tab. Returns its height.
pub(super) fn group(ui: &Ui, view: &mut View, info: project::Info, top: f32) -> f32 {
    if !view.group(ui, title(top), "Monitor over USB", NAME) {
        return HEAD;
    }
    let mut y = top + HEAD;
    let Some(monitor) = info.monitor else {
        if button(ui, cell(0, 1, y + ROW / 2.), "Connect", Style::Primary) {
            view.action = Some(Action::Connect);
        }
        return HEAD + ROW + GAP;
    };
    if !monitor.answers() {
        let at = row(ui, &mut y, true);
        text(ui, LEFT, at, monitor.silence(), LABEL);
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
        let from = pos2(RIGHT - REMOVE, at - BASE - BUTTON / 2.);
        let rect = Rect::from_min_size(from, vec2(REMOVE, BUTTON));
        if button(ui, rect, "Remove", Style::Destructive) {
            view.action = Some(Action::Remove(i));
        }
    }
    separator(ui, y);
    let at = cell(0, 1, y + GAP + BUTTON / 2.);
    if button(ui, at, "Disconnect", Style::Secondary) {
        view.action = Some(Action::Disconnect);
    }
    y + BUTTON + 3. * GAP - top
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
