use super::{options, View};
use crate::{controls::Controls, kit::Column};
use air_display::app::App;
use egui::Ui;
use std::time::Instant;

/// True when the device changed.
pub(super) fn draw(
    ui: &mut Ui,
    view: &mut View,
    controls: &mut Controls,
    app: &mut App,
    monitor: bool,
) -> bool {
    let mut changed = false;
    let mut column = Column::new(ui);
    // The simulated device is out of the picture.
    if monitor {
        column.space(25.);
        column.note("The monitor's network is on its own screen: open Settings there.");
        return false;
    }
    if column.group(&mut view.folded, "Wi-Fi") {
        if let Some(link) = options(&mut column, "Signal", controls.link) {
            controls.set_link(app, link, Instant::now());
            changed = true;
        }
        if let Some(scan) = options(&mut column, "Scan results", controls.scan) {
            controls.scan = scan;
        }
        if let Some(join) = options(&mut column, "Joining", controls.join) {
            controls.join = join;
        }
    }
    if column.group(&mut view.folded, "Services") {
        if let Some(broker) = options(&mut column, "MQTT", controls.broker) {
            controls.set_broker(app, broker);
            changed = true;
        }
        if let Some(web) = options(&mut column, "Web access", controls.web) {
            controls.set_web(app, web);
            changed = true;
        }
        if let Some(update) = options(&mut column, "Update", controls.update) {
            controls.set_update(app, update);
            changed = true;
        }
    }
    column.finish();
    changed
}
