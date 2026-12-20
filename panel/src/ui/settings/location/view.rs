use crate::locale::Key;
use crate::location::View;
use crate::nav::Navigation;
use crate::settings::{self, HEIGHT, PITCH};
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

impl Navigation {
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
                self.weather.source_label(locale),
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

impl Egui {
    pub(in crate::ui) fn city_row(&self, row: usize) -> Option<(&str, bool)> {
        let prefs = &self.nav.screen.prefs;
        let editor = &self.nav.location;
        if editor.show_saved_city && row == 0 {
            return Some((prefs.location.label(prefs.locale), true));
        }
        let (key, label) = editor.place_at(row)?;
        Some((
            prefs.locale.text(label),
            prefs.location.place_id().is_none() && prefs.location.key() == Some(key),
        ))
    }

    pub(in crate::ui) fn location_header(
        &self,
        header: &Painter,
        view: View,
        status: bool,
        searching: bool,
    ) {
        let locale = self.nav.screen.prefs.locale;
        let title = match view {
            View::Main => locale.text(Key::Location),
            View::Search => locale.text(Key::LocationFind),
            View::List => locale.text(Key::LocationChoose),
            View::Results => self.nav.location.search.keyboard.text().trim(),
        };
        self.back(header, 30., self.nav.page.keyboard());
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

    fn guide_city(&self, p: &Painter) {
        let prefs = &self.nav.screen.prefs;
        let locale = prefs.locale;
        let editor = &self.nav.location;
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
        button.paint(p, settings::FOOTER, locale.text(key), true);
    }

    pub(in crate::ui) fn location_page(&self, p: &Painter) -> bool {
        let Page::Location(view) = self.nav.page else {
            return false;
        };
        let prefs = self.nav.screen.prefs;
        let locale = prefs.locale;
        if view == View::Main && prefs.setup_pending {
            self.guide_city(p);
            return true;
        }
        let selected = prefs.location.key();
        let status = self
            .nav
            .location
            .search
            .online
            .as_ref()
            .and_then(|lookup| lookup.status);
        let editor = &self.nav.location;
        let searching = view == View::Results && editor.searching();
        let has_local = !editor.order.is_empty();
        let header = &self.fixed_header();
        if view != View::List {
            self.location_header(
                header,
                view,
                has_local && status.is_some(),
                searching && has_local,
            );
        }
        match view {
            View::Main => {
                self.nav
                    .location_list()
                    .paint(p, self.marks(), |y, on| self.nav.motion.switch(y, on));
            }
            View::Search => {
                let search = &self.nav.location.search;
                self.input_keyboard(
                    p,
                    &search.keyboard,
                    false,
                    locale.text(Key::LocationQuery),
                    locale.text(Key::LocationSearch),
                    search.valid(),
                );
                let hint = match (
                    search.empty,
                    self.nav.location.online_enabled,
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
                    let bounds = view.list();
                    let list = self.scrolling_body(p, bounds);
                    let scroll = editor.visual_scroll();
                    let first = ((scroll - nav::MENU_TOP).max(0.) / PITCH) as usize;
                    for row in first.. {
                        let y = bounds.top() + row as f32 * PITCH - scroll;
                        if y >= bounds.bottom() {
                            break;
                        }
                        let Some((name, checked)) = self.city_row(row) else {
                            break;
                        };
                        self.option(&list, y, name, "", Some(checked));
                    }
                    self.fade_under_header(&list, bounds.top(), scroll);
                    self.location_header(p, view, false, false);
                }
                widgets::list_scrollbar(p, view.list(), editor.scroll, editor.max_scroll(view));
            }
            View::Results => {
                if searching {
                    if !has_local {
                        self.loading_indicator(p);
                        return true;
                    }
                    self.connecting_indicator(header, pos2(650., 60.));
                }
                let bounds = view.list();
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
                let first = ((scroll - nav::MENU_TOP).max(0.) / PITCH) as usize;
                for row in first.. {
                    let y = bounds.top() + row as f32 * PITCH - scroll;
                    if y >= bounds.bottom() {
                        break;
                    }
                    if let Some(place) = editor.online_at(row) {
                        list.rect_filled(settings::at(y), settings::RADIUS, settings::SURFACE);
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
                        continue;
                    }
                    let Some((name, checked)) = self.city_row(row) else {
                        break;
                    };
                    if y + HEIGHT > bounds.top() - nav::MENU_TOP {
                        self.option(&list, y, name, "", Some(checked));
                    }
                }
                if editor.max_scroll(view) > 0. {
                    self.fade_under_header(&list, bounds.top(), scroll);
                    widgets::list_scrollbar(p, view.list(), editor.scroll, editor.max_scroll(view));
                }
            }
        }
        true
    }
}
