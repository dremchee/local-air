//! The list of screens at the bottom of every tab.
use super::View;
use crate::{
    controls::Controls,
    kit::{divider, menu, text, theme, Column},
};
use air_display::{
    app::{installation::Phase, App},
    nav::Page,
    screen::Mode,
    system::Power,
};
use egui::Ui;

pub(super) const NAMES: [&str; 6] = [
    "Home",
    "Power menu",
    "Screen saver",
    "First setup",
    "Screen off",
    "USB install",
];

/// The place in `NAMES` of the screen the display shows.
pub(super) fn shown_screen(app: &App) -> Option<usize> {
    let page = app.navigation.page;
    let offer = app.maintenance.installation.phase == Phase::Offer;
    match app.screen.mode {
        Mode::Saver => Some(2),
        Mode::Off => Some(4),
        Mode::Active if app.power != Power::Closed => Some(1),
        Mode::Active if page == Page::Installation || offer => Some(5),
        Mode::Active if page == Page::Sensors => Some(0),
        Mode::Active if app.guide_pending() => Some(3),
        Mode::Active => None,
    }
}

/// The name of the screen on the display: one of the list, else its page.
pub(super) fn screen_name(app: &App) -> String {
    if let Some(shown) = shown_screen(app) {
        return NAMES[shown].into();
    }
    if let Page::Offset(view) = app.navigation.page {
        use air_display::offset::View;
        return match view {
            View::Sensors => "Sensors",
            View::Visible => "Home readings",
            View::Main | View::Edit | View::Keyboard => "Offsets",
            _ => "Sensor calibration",
        }
        .into();
    }
    // `DateTime(Zone)` becomes `Date time`.
    let page = format!("{:?}", app.navigation.page);
    let mut name = String::new();
    for c in page.chars().take_while(char::is_ascii_alphanumeric) {
        if c.is_ascii_uppercase() && !name.is_empty() {
            name.push(' ');
            name.push(c.to_ascii_lowercase());
        } else {
            name.push(c);
        }
    }
    name
}

/// True when another screen was picked.
pub(super) fn draw(ui: &mut Ui, view: &View, app: &mut App) -> bool {
    let top = view.bottom();
    divider(ui, top, theme::DIVIDER);
    let baseline = Column::at(ui, top).row();
    text(ui, theme::LEFT, baseline, "Screens", theme::NAME);
    let Some(picked) = menu(ui, "Screens", baseline, &screen_name(app), &NAMES) else {
        return false;
    };
    wake(app);
    match picked {
        0 => {
            app.navigation.page = Page::Sensors;
            app.navigation.scroll = 0.;
        }
        1 => app.power = Power::Menu,
        2 => app.screen.show_saver(),
        3 => app.begin_guide(),
        4 => app.screen.mode = Mode::Off,
        _ => Controls::offer_install(app),
    }
    true
}

/// Leave whatever covers the pages before opening one.
pub(super) fn wake(app: &mut App) {
    app.power = Power::Closed;
    app.maintenance.installation.phase = Phase::Hidden;
    let now = app.navigation.motion.now;
    app.screen.wake(now);
    app.navigation.motion.cancel();
}
