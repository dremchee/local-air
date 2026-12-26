//! The monitor on USB, or the way to it, and the simulated device.
use super::{
    options,
    project::{Action, Info},
    View,
};
use crate::{
    controls::Controls,
    kit::{
        button,
        theme::{BASE, BUTTON, GAP, RIGHT},
        Column, Style,
    },
};
use air_display::{app::App, locale::Locale};
use egui::{pos2, vec2, Rect, Ui};
use serde_json::Value;

/// The width of the button that removes an add-on.
const REMOVE: f32 = 80.;

/// True when the device changed. `observe` is set when a reading did.
pub(super) fn draw(
    ui: &mut Ui,
    view: &mut View,
    controls: &mut Controls,
    app: &mut App,
    state: &mut Value,
    info: Info,
    observe: &mut bool,
) -> bool {
    let mut column = Column::new(ui);
    if column.group(&mut view.folded, "Monitor over USB") {
        let action = monitor(&mut column, info);
        view.action = action.or(view.action);
        column.space(GAP);
    }
    // The simulated device is out of the picture while a monitor is shown.
    let changed = info.monitor.is_none() && {
        let powered = power(&mut column, view, controls, app);
        time(&mut column, view, controls, app, state, observe) | powered
    };
    column.finish();
    changed
}

fn monitor(column: &mut Column, info: Info) -> Option<Action> {
    let Some(monitor) = info.monitor else {
        return column
            .button("Connect", Style::Primary)
            .then_some(Action::Connect);
    };
    let mut action = None;
    if !monitor.answers() {
        column.named(monitor.silence());
    }
    for (name, value) in &monitor.facts {
        column.fact(name, value);
    }
    for (i, (_, name)) in monitor.addons.iter().enumerate() {
        let middle = column.named(name) - BASE;
        let from = pos2(RIGHT - REMOVE, middle - BUTTON / 2.);
        let place = Rect::from_min_size(from, vec2(REMOVE, BUTTON));
        if button(column.ui, place, "Remove", Style::Destructive) {
            action = Some(Action::Remove(i));
        }
    }
    if !info.waiting && column.button("Disconnect", Style::Secondary) {
        action = Some(Action::Disconnect);
    }
    action
}

fn power(column: &mut Column, view: &mut View, controls: &mut Controls, app: &mut App) -> bool {
    let mut changed = false;
    if column.group(&mut view.folded, "Power") {
        if let Some(supply) = options(column, "Power source", controls.supply) {
            controls.set_supply(app, supply);
            changed = true;
        }
        let battery = app.battery.unwrap_or_default();
        let shown = format!("{battery} %");
        let level = f64::from(battery);
        let moved = column.slider("Battery level", level, 0.0..=100., 1., true, &shown);
        if let Some(level) = moved {
            app.battery = Some(level as u8);
            changed = true;
        }
    }
    changed
}

fn time(
    column: &mut Column,
    view: &mut View,
    controls: &mut Controls,
    app: &mut App,
    state: &mut Value,
    observe: &mut bool,
) -> bool {
    let mut changed = false;
    if column.group(&mut view.folded, "Time & language") {
        let mut clock = !app.screen.clock_unavailable;
        let toggled = column.checkbox("Clock is set", clock);
        clock ^= toggled;
        let hours = controls.clock;
        let shown = format!("{hours:.2} h");
        let moved = column.slider("Time offset", hours, 0.0..=24., 0.25, clock, &shown);
        if toggled || moved.is_some() {
            controls.set_clock(state, moved.unwrap_or(hours), clock);
            *observe = true;
        }
        // The LCD font of the simulator has no Chinese characters.
        let locales: Vec<_> = Locale::ALL.into_iter().filter(|l| !l.chinese()).collect();
        let names: Vec<_> = locales.iter().map(|locale| locale.name()).collect();
        let current = app.screen.prefs.locale.name();
        if let Some(i) = column.choice("Language", current, &names) {
            app.screen.prefs.locale = locales[i];
            changed = true;
        }
        let error = &mut app.screen.save_error;
        if column.checkbox("Settings cannot be saved", *error) {
            *error = !*error;
            changed = true;
        }
    }
    changed
}
