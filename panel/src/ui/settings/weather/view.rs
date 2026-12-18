use super::{list_kind, Kind, State, View, BUILTIN, LIST, MAX_SCROLL};
use crate::locale::{Key, Locale};
use crate::settings;
use crate::ui::{
    widgets::{fit_label, Button},
    *,
};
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
    pub(in crate::ui) fn weather_page(&self, p: &Painter) -> bool {
        let Page::Weather(view) = self.nav.page else {
            return false;
        };
        let e = &self.nav.weather;
        let config = &e.draft;
        let kind = config.kind;
        let locale = self.nav.screen.prefs.locale;
        let text = |key| locale.text(key);
        let title = match view {
            View::Kind => text(Key::WeatherProvider),
            View::Main if kind.custom() => text(Key::WeatherCustom),
            View::Main => source(kind, locale),
        };
        let header = &self.fixed_header();
        self.image(header, "back", 30., 30.);
        fit_label(
            header,
            130.,
            60.,
            Align2::LEFT_CENTER,
            title,
            Color32::WHITE,
            555.,
        );
        let hint = |y, value: &str| {
            p.text(
                pos2(360., y),
                Align2::CENTER_CENTER,
                value,
                widgets::fit_font(p, value, 24., 635.),
                Color32::from_white_alpha(180),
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
                let city = self.nav.screen.prefs.location;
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
                Button::Primary.paint(p, settings::row(5), text(Key::MqttApply), can_save);
            }
            View::Kind => {
                let list = self.scrolling_body(p, LIST);
                for (i, k) in BUILTIN.into_iter().enumerate() {
                    let y = settings::top(i) - e.scroll;
                    if y < LIST.bottom() && y + settings::HEIGHT > 0. {
                        let pending =
                            k == kind && matches!(e.state, State::Checking(_) | State::Saving);
                        let selected = k == list_kind(e.current().kind);
                        let error = match e.state {
                            State::SaveError if k == kind => Some(Key::SaveError),
                            State::Failed | State::Invalid if k == kind => Some(Key::ForecastError),
                            _ => None,
                        };
                        let detail = if k.keyed() && !pending && error.is_none() {
                            text(if e.profile(k).is_some() {
                                Key::WeatherKeySaved
                            } else {
                                Key::WeatherKeyRequired
                            })
                        } else {
                            ""
                        };
                        self.option(
                            &list,
                            y,
                            source(k, locale),
                            detail,
                            Some(selected && !pending),
                        );
                        if pending {
                            self.connecting_indicator(&list, pos2(640., y + 40.));
                        } else if let Some(key) = error {
                            let value = text(key);
                            list.text(
                                pos2(if selected { 610. } else { 660. }, y + 40.),
                                Align2::RIGHT_CENTER,
                                value,
                                widgets::fit_font(&list, value, 24., 330.),
                                settings::MUTED,
                            );
                        }
                    }
                }
                let active = e.current().kind.custom();
                self.option(
                    &list,
                    settings::top(BUILTIN.len()) - e.scroll,
                    text(Key::WeatherCustom),
                    "",
                    active.then_some(true),
                );
                self.fade_under_header(&list, LIST.top(), e.scroll);
                let height = LIST.height() * LIST.height() / (LIST.height() + MAX_SCROLL);
                let top = LIST.top() + (LIST.height() - height) * e.scroll / MAX_SCROLL;
                p.rect_filled(
                    Rect::from_min_size(pos2(701., top), vec2(5., height)),
                    2.5,
                    Color32::from_rgb(94, 95, 114),
                );
            }
        }
        true
    }
}
