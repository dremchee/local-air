use super::*;
use crate::app::grid::MENU_GRID;
use crate::locale::Key;
use crate::nav::MENU_TOP;
use air_ui::container::Grid;
pub(super) const MENU: [(Key, &str); nav::MENU_PAGES.len()] = [
    (Key::Screen, "screen"),
    (Key::Navigation, "navigation"),
    (Key::Language, "language"),
    (Key::DateTime, "datetime"),
    (Key::Location, "location"),
    (Key::Units, "unit"),
    (Key::Standard, "standard"),
    (Key::Sensors, "offset"),
    (Key::WebAccess, "web"),
    (Key::PrivateCloud, "private"),
    (Key::SystemUpdate, "upgrade"),
    (Key::ResetSettings, "reset"),
    (Key::About, "about"),
];

#[cfg(test)]
use air_ui::widget::tile::{label as tile_label, label_width, LABEL_WIDTH};
use air_ui::widget::MenuTile;

impl Egui {
    pub(super) fn menu_header(&self, app: &App, p: &Painter) {
        self.page_header(app, p, app.screen.prefs.locale.text(Key::Settings));
    }

    pub(super) fn menu(&self, app: &App, p: &Painter) {
        if self.gpu_active() {
            let scroll = app.visual_scroll();
            self.menu_grid_at(app, p, MENU_TOP - scroll);
            self.fade_under_header(p, MENU_TOP, scroll);
            self.menu_header(app, p);
        }
        self.scroll_indicator(app, p, SIDE as f32);
    }
    pub(super) fn menu_grid(&self, app: &App, p: &Painter) {
        self.menu_grid_at(app, p, 0.);
    }

    fn menu_grid_at(&self, app: &App, p: &Painter, offset: f32) {
        for (index, (title, key)) in MENU.into_iter().enumerate() {
            let tile = Grid {
                origin: crate::input::geometry::point(MENU_GRID.origin.x, offset),
                ..MENU_GRID
            }
            .cell(index);
            if self.gpu_active() && !p.clip_rect().intersects(tile.into()) {
                continue;
            }

            MenuTile {
                title: app.screen.prefs.locale.text(title),
                icon: self.icon(key),
            }
            .paint(p, tile.into());
        }
        if app.addons.listed().next().is_some() {
            let tile = Grid {
                origin: crate::input::geometry::point(MENU_GRID.origin.x, offset),
                ..MENU_GRID
            }
            .cell(MENU.len());
            MenuTile {
                title: app.screen.prefs.locale.text(Key::AddOns),
                icon: self.icon("addons"),
            }
            .paint(p, tile.into());
        }
    }
}

#[cfg(test)]
mod tests;
