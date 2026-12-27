use crate::app::App;
use crate::locale::Key;
use crate::location::View;
use crate::ui::settings::{self};
use crate::ui::widgets::fit_label;
use crate::ui::*;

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
        let shortcut = self.settings_shortcut_button(app, header);
        fit_label(
            header,
            130.,
            if status { 38. } else { 60. },
            Align2::LEFT_CENTER,
            title,
            Color32::WHITE,
            if searching || shortcut { 480. } else { 560. },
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
