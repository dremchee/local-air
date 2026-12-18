use crate::locale::Key;
use crate::location::View;
use crate::settings::{self, HEIGHT, PITCH};
use crate::ui::widgets::fit_label;
use crate::ui::*;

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

    pub(in crate::ui) fn location_page(&self, p: &Painter) -> bool {
        let Page::Location(view) = self.nav.page else {
            return false;
        };
        let prefs = self.nav.screen.prefs;
        let locale = prefs.locale;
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
                self.option(
                    p,
                    settings::top(0),
                    locale.text(Key::LocationPlace),
                    if selected.is_none() {
                        locale.text(Key::LocationFind)
                    } else {
                        prefs.location.label(locale)
                    },
                    None,
                );
                self.option(
                    p,
                    settings::top(1),
                    locale.text(Key::WeatherProvider),
                    self.nav.weather.source_label(locale),
                    None,
                );
                if selected.is_some() {
                    widgets::Button::Secondary.paint(
                        p,
                        settings::row(2),
                        locale.text(Key::LocationClear),
                        true,
                    );
                }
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
                    let scroll = editor.scroll.round().clamp(0., editor.max_scroll(view));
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
                self.location_scrollbar(p, view);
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
                let first = ((editor.scroll - nav::MENU_TOP).max(0.) / PITCH) as usize;
                for row in first.. {
                    let y = bounds.top() + row as f32 * PITCH - editor.scroll;
                    if y >= bounds.bottom() {
                        break;
                    }
                    if let Some(place) = editor.online_at(row) {
                        list.rect_filled(settings::at(y), settings::RADIUS, settings::TILE);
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
                    self.fade_under_header(&list, bounds.top(), editor.scroll);
                    self.location_scrollbar(p, view);
                }
            }
        }
        true
    }

    fn location_scrollbar(&self, p: &Painter, view: View) {
        let editor = &self.nav.location;
        let bounds = view.list();
        let max_scroll = editor.max_scroll(view);
        if max_scroll == 0. {
            return;
        }
        let list_height = bounds.height();
        let height = (list_height * list_height / (list_height + max_scroll)).max(32.);
        let top = bounds.top() + (list_height - height) * editor.scroll / max_scroll;
        p.rect_filled(
            Rect::from_min_size(pos2(701., top), vec2(5., height)),
            2.5,
            Color32::from_rgb(94, 95, 114),
        );
    }
}
