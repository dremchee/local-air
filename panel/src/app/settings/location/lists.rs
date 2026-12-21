//! The rows of the location pages.
use super::View;
use crate::{
    app::App,
    locale::Key,
    nav,
    settings::{self, HEIGHT, PITCH},
};
use air_ui::{
    container::Grid,
    widget::list::{Item, Line, List},
};

/// What a tap on the main location page does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LocationAction {
    Places,
    Weather,
    Clear,
}

impl App {
    /// The main location page: the place, the weather provider and, once a
    /// place is chosen, a button that clears it.
    pub(crate) fn location_list(&self) -> List<'static, LocationAction> {
        let prefs = &self.screen.prefs;
        let locale = prefs.locale;
        let place = if prefs.location.key().is_none() {
            locale.text(Key::LocationFind)
        } else {
            prefs.location.label(locale)
        };
        let link = |key, value: &str, action| {
            Item::new(
                Line::Link {
                    name: locale.text(key),
                    value: value.into(),
                },
                action,
            )
        };
        let mut items = vec![
            link(Key::LocationPlace, place, LocationAction::Places),
            link(
                Key::WeatherProvider,
                self.editors.weather.source_label(locale),
                LocationAction::Weather,
            ),
        ];
        if prefs.location.key().is_some() {
            items.push(Item::new(
                Line::Button {
                    text: locale.text(Key::LocationClear),
                    kind: air_ui::widget::Button::Secondary,
                    enabled: true,
                },
                LocationAction::Clear,
            ));
        }
        List::new(settings::LIST_ROWS, items)
    }
}

/// One place of the list, marked when chosen.
pub(crate) fn city_line(name: &str, chosen: bool) -> Line<'static> {
    Line::Choice {
        name: name.to_owned(),
        detail: "",
        chosen,
    }
}

impl App {
    /// The name of a place row and whether it is the chosen place.
    pub(crate) fn city_row(&self, row: usize) -> Option<(&str, bool)> {
        let prefs = &self.screen.prefs;
        let editor = &self.editors.location;
        if editor.show_saved_city && row == 0 {
            return Some((prefs.location.label(prefs.locale), true));
        }
        let (key, label) = editor.place_at(row)?;
        Some((
            prefs.locale.text(label),
            prefs.location.place_id().is_none() && prefs.location.key() == Some(key),
        ))
    }

    /// The place rows that reach into the list of `view` at `scroll`,
    /// starting with the row under the title fade. A tap gives the row. An
    /// online result is a custom row with a second line that the page
    /// paints itself.
    pub(crate) fn city_list(&self, view: View, scroll: f32) -> List<'static, usize> {
        let bounds = view.list();
        let first = ((scroll - nav::MENU_TOP).max(0.) / PITCH) as usize;
        let mut items = Vec::new();
        for row in first.. {
            let y = bounds.min.y + row as f32 * PITCH - scroll;
            if y >= bounds.max.y {
                break;
            }
            if self.editors.location.online_at(row).is_some() {
                items.push(Item::new(Line::Custom, row));
                continue;
            }
            let Some((name, chosen)) = self.city_row(row) else {
                break;
            };
            // Search results leave out a place hidden in the gap above.
            let line = if view == View::Results && y + HEIGHT <= bounds.min.y - nav::MENU_TOP {
                Line::Blank
            } else {
                city_line(name, chosen)
            };
            items.push(Item::new(line, row));
        }
        let grid = Grid::new(
            (bounds.min.x, bounds.min.y),
            1,
            (settings::WIDTH, HEIGHT),
            (0., settings::GAP),
        );
        let mut list = List::new(grid, items)
            .starting_at(first)
            .scrolled(bounds.into(), scroll);
        // Every row from the first one under the fade is laid out, as before.
        list.paint_hidden = true;
        list
    }
}
