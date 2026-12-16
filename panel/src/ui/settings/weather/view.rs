use super::{fields, list_kind, Field, Kind, State, View, BUILTIN, CUSTOM, LIST, MAX_SCROLL};
use crate::locale::{Key, Locale};
use crate::settings;
use crate::ui::{
    widgets::{fit_label, Button},
    *,
};

fn source(kind: Kind, locale: Locale) -> &'static str {
    match kind {
        Kind::Off => locale.text(Key::Disabled),
        Kind::OpenMeteo | Kind::OpenMeteoDirect => "Open-Meteo",
        Kind::Local => locale.text(Key::WeatherLocal),
        Kind::Json => locale.text(Key::WeatherJson),
        Kind::WeatherApi => "WeatherAPI.com",
        Kind::OpenWeather => "OpenWeather",
        Kind::MetNorway => "MET Norway",
        Kind::Wttr => "wttr.in",
    }
}

fn label(field: Field, locale: Locale) -> &'static str {
    match field {
        Field::Url => "URL",
        Field::ApiKey => locale.text(Key::WeatherApiKey),
    }
}

fn example(field: Field, kind: Kind, locale: Locale) -> &'static str {
    match field {
        Field::Url => "http://192.168.1.10:18088/v1/forecast",
        Field::ApiKey => source(kind, locale),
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
            View::Custom => text(Key::WeatherCustom),
            View::Main => source(kind, locale),
            View::Input(field) => label(field, locale),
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
            View::Custom => {
                let hints = [Key::WeatherLocalHint, Key::WeatherJsonHint];
                for (i, format) in CUSTOM.into_iter().enumerate() {
                    let active = format == e.current().kind;
                    self.option(
                        p,
                        settings::top(i * 2),
                        source(format, locale),
                        "",
                        active.then_some(true),
                    );
                    hint(settings::row(i * 2 + 1).center().y, text(hints[i]));
                }
            }
            View::Main => {
                let api = matches!(kind, Kind::WeatherApi | Kind::OpenWeather);
                if kind == Kind::Json {
                    hint(settings::row(1).center().y, text(Key::WeatherJsonWeb));
                    if e.custom().is_none() {
                        return true;
                    }
                }
                for (i, &field) in fields(kind).iter().enumerate() {
                    let value = match field {
                        Field::ApiKey => &config.api_key,
                        Field::Url => &config.url,
                    };
                    // Both API keys and custom URLs may contain credentials.
                    let detail = if value.is_empty() {
                        text(Key::LocationUnset)
                    } else {
                        "••••••"
                    };
                    self.option(p, settings::top(i), label(field, locale), detail, None);
                }
                let city = self.nav.screen.prefs.location;
                if config.follows_city() {
                    let missing = city.coordinates().is_none();
                    let value = if missing {
                        text(Key::WeatherInvalidPlace)
                    } else {
                        city.label(locale)
                    };
                    let city_row = if kind == Kind::Json {
                        2
                    } else {
                        fields(kind).len()
                    };
                    hint(settings::row(city_row).center().y, value);
                }
                let message = match e.state {
                    State::Idle
                        if api || matches!(kind, Kind::Json | Kind::MetNorway | Kind::Wttr) =>
                    {
                        Some(Key::WeatherCurrentOnly)
                    }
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
                        self.option(&list, y, source(k, locale), "", Some(selected && !pending));
                        if pending {
                            self.connecting_indicator(&list, pos2(640., y + 40.));
                        } else if k == kind {
                            let message = match e.state {
                                State::SaveError => Some(Key::SaveError),
                                State::Failed | State::Invalid => Some(Key::ForecastError),
                                _ => None,
                            };
                            if let Some(key) = message {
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
                }
                let active = CUSTOM.contains(&e.current().kind);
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
            View::Input(field) => {
                self.input_keyboard(p, &e.keyboard, true, title, text(Key::Ok), true);
                hint(232., example(field, kind, locale));
            }
        }
        true
    }
}
