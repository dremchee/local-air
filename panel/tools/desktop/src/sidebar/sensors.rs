//! The readings: of the simulated sensors, which can be changed, or of the
//! monitor on USB.
use super::{options, reading, View};
use crate::{
    controls::{Choice, Controls, Sensor},
    kit::Column,
};
use air_display::{app::App, KEYS};
use egui::Ui;
use serde_json::Value;

fn name(key: &str) -> &'static str {
    match key {
        "pm25" => "PM2.5",
        "tvoc" => "tVOC",
        "co2" => "CO₂",
        "humidity" => "Humidity",
        _ => "Temperature",
    }
}

/// True when a reading changed.
pub(super) fn draw(
    ui: &mut Ui,
    view: &mut View,
    controls: &mut Controls,
    state: &mut Value,
) -> bool {
    let mut observe = false;
    let mut column = Column::new(ui);
    for (i, key) in KEYS.into_iter().enumerate() {
        let (unit, range, step) = match key {
            "pm25" => ("µg/m³", 0.0..=500., 1.),
            "tvoc" => ("ppb", 0.0..=5000., 1.),
            "co2" => ("ppm", 400.0..=5000., 1.),
            "humidity" => ("%", 0.0..=100., 1.),
            _ => ("°C", -10.0..=50., 0.1),
        };
        let current = Controls::sensor(state, i);
        // The arrow keys change the same number.
        if let Some(value) = reading(state, i) {
            controls.live[i] = value;
        }
        let live = current == Sensor::Live && reading(state, i).is_some();
        let value = if live {
            let decimals = usize::from(step < 1.);
            format!("{:.decimals$} {unit}", controls.live[i])
        } else {
            format!("-- {unit}")
        };
        if !column.group(&mut view.folded, name(key)) {
            // A folded sensor still says what it reads.
            column.aside(if live { &value } else { current.label() });
            continue;
        }
        let picked = options(&mut column, "State", current);
        let moved = column.slider("Value", controls.live[i], range, step, live, &value);
        if let Some(value) = moved {
            controls.live[i] = value;
        }
        if let Some(sensor) = picked.or(moved.map(|_| Sensor::Live)) {
            controls.set_sensor(state, i, sensor);
            observe = true;
        }
    }
    column.finish();
    observe
}

/// What the monitor measures.
pub(super) fn measured(ui: &mut Ui, app: &App) {
    let mut column = Column::new(ui);
    column.title("Measured by the monitor");
    for (i, (_, value, unit)) in app.readings().enumerate() {
        let value = format!("{} {unit}", value.unwrap_or("--"));
        column.value(name(KEYS[i]), &value);
    }
    column.finish();
}
