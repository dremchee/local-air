use crate::app::App;
use crate::locale::Key;
use crate::location::View;
use crate::ui::settings::{self, HEIGHT, PITCH};
use crate::ui::widgets::fit_label;
use crate::ui::*;
use air_ui::widget::list::{Item, Line, List};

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
pub(in crate::ui) fn city_line(name: &str, chosen: bool) -> Line<'static> {
    Line::Choice {
        name: name.to_owned(),
        detail: "",
        chosen,
    }
}

impl App {
    /// The name of a place row and whether it is the chosen place.
    pub(in crate::ui) fn city_row(&self, row: usize) -> Option<(&str, bool)> {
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
    pub(in crate::ui) fn city_list(&self, view: View, scroll: f32) -> List<'static, usize> {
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
        let grid = air_ui::container::Grid {
            origin: bounds.min.into(),
            ..settings::LIST_ROWS
        };
        let mut list = List::new(grid, items)
            .starting_at(first)
            .scrolled(bounds.into(), scroll);
        // Every row from the first one under the fade is laid out, as before.
        list.paint_hidden = true;
        list
    }
}

impl Egui {
    pub(in crate::ui) fn location_header(
        &self,
        app: &App,
        header: &Painter,
        view: View,
        status: bool,
        searching: bool,
    ) {
        let locale = app.screen.prefs.locale;
        let title = match view {
            View::Main => locale.text(Key::Location),
            View::Search => locale.text(Key::LocationFind),
            View::List => locale.text(Key::LocationChoose),
            View::Results => app.editors.location.search.keyboard.text().trim(),
        };
        self.back(header, 30., app.navigation.page.keyboard());
        fit_label(
            header,
            130.,
            if status { 38. } else { 60. },
            Align2::LEFT_CENTER,
            title,
            Color32::WHITE,
            if searching { 480. } else { 560. },
        );
        if view == View::List {
            self.option(
                header,
                settings::top(0),
                locale.text(Key::LocationFind),
                "",
                None,
            );
        }
    }

    fn guide_city(&self, app: &App, p: &Painter) {
        let prefs = &app.screen.prefs;
        let locale = prefs.locale;
        let editor = &app.editors.location;
        self.guide_header(p, locale.text(Key::Location), 3);
        let pin = pos2(360., 224.);
        p.circle_filled(pin, 72., ACCENT.gamma_multiply(0.13));
        p.image(
            self.icons["location"].id(),
            Rect::from_center_size(pin, vec2(72., 72.)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            ACCENT,
        );
        let hint = if editor.stock_city.is_some() {
            Key::GuideCheckCity
        } else if editor.check_zone {
            Key::GuideCheckZone
        } else {
            Key::GuideCity
        };
        fit_label(
            p,
            360.,
            350.,
            Align2::CENTER_CENTER,
            locale.text(hint),
            color::variant::HINT,
            settings::WIDTH,
        );
        let selected = prefs.location.key().is_some();
        let city = if selected {
            prefs.location.label(locale)
        } else {
            editor
                .stock_city
                .as_deref()
                .unwrap_or(locale.text(Key::LocationFind))
        };
        self.option(
            p,
            settings::top(3),
            locale.text(Key::LocationPlace),
            city,
            None,
        );
        let zone = crate::datetime::ZONES[prefs.clock.zone as usize].1;
        self.option(
            p,
            settings::top(4),
            locale.text(Key::TimeZone),
            locale.text(zone),
            None,
        );
        let (button, key) = if selected {
            (widgets::Button::Primary, Key::Done)
        } else {
            (widgets::Button::Secondary, Key::Skip)
        };
        air_ui::widget::footer::Action {
            text: locale.text(key),
            kind: button,
            enabled: true,
        }
        .paint(p, settings::FOOTER);
    }

    pub(in crate::ui) fn location_page(&self, app: &App, p: &Painter) -> bool {
        let Page::Location(view) = app.navigation.page else {
            return false;
        };
        let prefs = app.screen.prefs;
        let locale = prefs.locale;
        if view == View::Main && prefs.setup_pending {
            self.guide_city(app, p);
            return true;
        }
        let selected = prefs.location.key();
        let status = app
            .editors
            .location
            .search
            .online
            .as_ref()
            .and_then(|lookup| lookup.status);
        let editor = &app.editors.location;
        let searching = view == View::Results && editor.searching();
        let has_local = !editor.order.is_empty();
        let header = &self.fixed_header();
        if view != View::List {
            self.location_header(
                app,
                header,
                view,
                has_local && status.is_some(),
                searching && has_local,
            );
        }
        match view {
            View::Main => {
                app.location_list()
                    .paint(p, self.marks(), |y, on| app.navigation.motion.switch(y, on));
            }
            View::Search => {
                let search = &app.editors.location.search;
                self.input_keyboard(
                    app,
                    p,
                    &search.keyboard,
                    false,
                    locale.text(Key::LocationQuery),
                    locale.text(Key::LocationSearch),
                    search.valid(),
                );
                let hint = match (
                    search.empty,
                    app.editors.location.online_enabled,
                    locale.chinese(),
                ) {
                    (true, _, _) => locale.text(Key::LocationNoResults).to_owned(),
                    (_, true, true) => format!(
                        "{} · {}",
                        locale.text(Key::LocationOnline),
                        locale.text(Key::LocationLatin)
                    ),
                    (_, true, _) => locale.text(Key::LocationOnline).to_owned(),
                    (_, _, true) => locale.text(Key::LocationLatin).to_owned(),
                    _ => return true,
                };
                fit_label(
                    p,
                    360.,
                    232.,
                    Align2::CENTER_CENTER,
                    &hint,
                    settings::MUTED,
                    620.,
                );
            }
            View::List => {
                if self.gpu_active() {
                    let bounds = Rect::from(view.list());
                    let list = self.scrolling_body(p, bounds);
                    let scroll = editor.visual_scroll();
                    app.city_list(view, scroll)
                        .paint(&list, self.marks(), |_, _| 0.);
                    self.fade_under_header(&list, bounds.top(), scroll);
                    self.location_header(app, p, view, false, false);
                }
                widgets::list_scrollbar(
                    p,
                    view.list().into(),
                    editor.scroll,
                    editor.max_scroll(view),
                );
            }
            View::Results => {
                if searching {
                    if !has_local {
                        self.loading_indicator(app, p);
                        return true;
                    }
                    self.connecting_indicator(app, header, pos2(650., 60.));
                }
                let bounds = Rect::from(view.list());
                let list = self.scrolling_body(p, bounds);
                if let Some(status) = status {
                    let text = locale.text(status);
                    if !has_local {
                        fit_label(
                            p,
                            360.,
                            360.,
                            Align2::CENTER_CENTER,
                            text,
                            settings::MUTED,
                            620.,
                        );
                        return true;
                    }
                    header.text(
                        pos2(130., 86.),
                        Align2::LEFT_CENTER,
                        text,
                        crate::ui::widgets::fit_font(p, text, 24., 560.),
                        settings::MUTED,
                    );
                }
                let scroll = editor.visual_scroll();
                let rows = app.city_list(view, scroll);
                let online = |index: usize, rect: Rect| {
                    let Some(&row) = rows.items[index].action.as_ref() else {
                        return;
                    };
                    let y = rect.top();
                    if let Some(place) = editor.online_at(row) {
                        list.rect_filled(rect, settings::RADIUS, settings::SURFACE);
                        fit_label(
                            &list,
                            60.,
                            y + 23.,
                            Align2::LEFT_CENTER,
                            place.city.label(locale),
                            Color32::WHITE,
                            550.,
                        );
                        list.text(
                            pos2(60., y + 56.),
                            Align2::LEFT_CENTER,
                            &place.detail,
                            crate::ui::widgets::fit_font(&list, &place.detail, 23., 550.),
                            settings::MUTED,
                        );
                        if prefs.location.place_id() == place.city.place_id()
                            || (prefs.location.place_id().is_none()
                                && editor
                                    .place_at(row)
                                    .is_some_and(|(key, _)| selected == Some(key)))
                        {
                            self.image(&list, "checked", 628., y + 29.);
                        }
                    }
                };
                rows.paint_with(&list, self.marks(), |_, _| 0., online);
                if editor.max_scroll(view) > 0. {
                    self.fade_under_header(&list, bounds.top(), scroll);
                    widgets::list_scrollbar(
                        p,
                        view.list().into(),
                        editor.scroll,
                        editor.max_scroll(view),
                    );
                }
            }
        }
        true
    }
}
