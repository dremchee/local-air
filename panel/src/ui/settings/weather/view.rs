use super::{list_kind, Kind, State, View, BUILTIN, MAX_SCROLL};
use crate::locale::{Key, Locale};
use crate::ui::settings;
use crate::ui::settings::LIST;
use crate::ui::{widgets::Button, *};
use crate::weather_provider::source;

// Where to enter what the LCD cannot: a URL or an API key.
fn web_hint(kind: Kind, configured: bool) -> Key {
    match kind {
        Kind::Local | Kind::Json if configured => Key::WeatherCustomSet,
        Kind::Local | Kind::Json => Key::WeatherCustomWeb,
        _ if configured => Key::WeatherApiKeySet,
        _ => Key::WeatherApiKeyWeb,
    }
}

impl super::Editor {
    pub(in crate::ui) fn source_label(&self, locale: Locale) -> &'static str {
        source(self.current().kind, locale)
    }
}

impl Egui {
    pub(in crate::ui) fn weather_page(&self, app: &App, p: &Painter) -> bool {
        let Page::Weather(view) = app.navigation.page else {
            return false;
        };
        let e = &app.editors.weather;
        let config = &e.draft;
        let kind = config.kind;
        let locale = app.screen.prefs.locale;
        let text = |key| locale.text(key);
        let title = match view {
            View::Kind => text(Key::WeatherProvider),
            View::Main if kind.custom() => text(Key::WeatherCustom),
            View::Main => source(kind, locale),
        };
        let header = &self.fixed_header();
        self.page_header(header, title);
        let hint = |y, value: &str| {
            p.text(
                pos2(360., y),
                Align2::CENTER_CENTER,
                value,
                widgets::fit_font(p, value, 24., 635.),
                color::variant::MUTED_WEATHER,
            );
        };
        match view {
            View::Main => {
                let api = kind.keyed();
                if kind.web() {
                    let configured = e.profile(kind).is_some();
                    self.option(p, settings::top(0), text(Key::WebAccess), "", None);
                    hint(
                        settings::row(1).center().y,
                        text(web_hint(kind, configured)),
                    );
                    if !configured {
                        return true;
                    }
                }
                let city = app.screen.prefs.location;
                if config.follows_city() {
                    let value = if city.coordinates().is_none() {
                        text(Key::WeatherInvalidPlace)
                    } else {
                        city.label(locale)
                    };
                    hint(settings::row(2).center().y, value);
                }
                let message = match e.state {
                    State::Idle if kind.current_only() => Some(Key::WeatherCurrentOnly),
                    State::Idle => None,
                    State::Invalid if api => Some(Key::WeatherInvalidApi),
                    State::Invalid => Some(Key::WeatherInvalid),
                    State::Checking(_) => Some(Key::MqttChecking),
                    State::Passed => Some(Key::WeatherPassed),
                    State::Failed => Some(Key::WeatherFailed),
                    State::Saving => Some(Key::MqttApplying),
                    State::SaveError => Some(Key::MqttApplyError),
                };
                if let Some(key) = message {
                    hint(settings::row(3).center().y, text(key));
                }
                let can_save = e.can_save();
                let check = if can_save {
                    Button::Secondary
                } else {
                    Button::Primary
                };
                check.paint(
                    p,
                    settings::row(4),
                    text(Key::WeatherCheck),
                    e.can_check(city),
                );
                air_ui::widget::footer::Action {
                    text: text(Key::MqttApply),
                    kind: Button::Primary,
                    enabled: can_save,
                }
                .paint(p, settings::FOOTER);
            }
            View::Kind => {
                let list = self.scrolling_body(p, LIST);
                let scroll = e.motion.visual(e.scroll).round();
                let kinds = e.kinds(locale, scroll);
                let switch = |y, on| app.navigation.motion.switch(y, on);
                kinds.paint_with(&list, self.marks(), switch, |i, row| {
                    let Some(&k) = BUILTIN.get(i) else {
                        return;
                    };
                    let y = row.top();
                    let (pending, error) = e.row_state(k);
                    if pending {
                        self.connecting_indicator(app, &list, pos2(640., y + 40.));
                    } else if let Some(key) = error {
                        let value = text(key);
                        let selected = k == list_kind(e.current().kind);
                        list.text(
                            pos2(if selected { 610. } else { 660. }, y + 40.),
                            Align2::RIGHT_CENTER,
                            value,
                            widgets::fit_font(&list, value, 24., 330.),
                            settings::MUTED,
                        );
                    }
                });
                self.fade_under_header(&list, LIST.top(), scroll);
                widgets::list_scrollbar(p, LIST, e.scroll, MAX_SCROLL);
            }
        }
        true
    }
}
