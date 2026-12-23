use super::{
    data::{valid_place_name, Hour, Report, Sky, State},
    App, Source,
};
use crate::{
    location::Selection,
    weather_provider::{Config, Fields, Kind},
};
use serde_json::Value;

// Paths select values only. There is no expression evaluator or interpolation.
fn lookup<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    if path.starts_with('/') {
        return root.pointer(path);
    }
    path.split('.').try_fold(root, |item, part| match item {
        Value::Array(values) => values.get(part.parse::<usize>().ok()?),
        _ => item.get(part),
    })
}

fn numeric(value: &Value, path: &str) -> Option<f64> {
    let item = lookup(value, path)?;
    item.as_f64().or_else(|| item.as_str()?.trim().parse().ok())
}

fn number(value: &Value, path: &str, low: f64, high: f64) -> Option<i16> {
    let n = numeric(value, path)?;
    (low..=high).contains(&n).then(|| n.round() as i16)
}

fn mapped(city: Selection, fields: &Fields, now: i64, root: &Value) -> Option<Report> {
    let temp = number(root, &fields.temperature, -100., 70.)?;
    let optional = |path: &str, high| {
        if path.is_empty() {
            Some(None)
        } else {
            number(root, path, 0., high).map(Some)
        }
    };
    let aqi = optional(&fields.aqi, 500.)?.map(|v| v as u16);
    let uv = optional(&fields.uv, 30.)?.map(|v| v as u8);
    let code = if fields.sky.is_empty() {
        None
    } else {
        let v = numeric(root, &fields.sky)?;
        if v.fract() != 0. || !(0. ..=99.).contains(&v) {
            return None;
        }
        Some(v as u8)
    };
    let sky = match code {
        None => Sky::Unknown,
        Some(0) => Sky::Sun,
        Some(1 | 2) => Sky::PartlyCloudy,
        Some(3) => Sky::Cloud,
        Some(45 | 48) => Sky::Fog,
        Some(71 | 73 | 75 | 77 | 85 | 86) => Sky::Snow,
        Some(51 | 53 | 55 | 56 | 57 | 61 | 63 | 65 | 66 | 67 | 80..=82 | 95 | 96 | 99) => Sky::Rain,
        _ => return None,
    };
    let place_name = if fields.name.is_empty() {
        None
    } else {
        let name = match fields.name.strip_prefix('=') {
            Some(literal) => literal,
            None => lookup(root, &fields.name)?.as_str()?,
        };
        if !valid_place_name(name) {
            return None;
        }
        Some(name.to_owned())
    };
    Some(Report {
        city,
        place_name,
        issued_s: now,
        clock_s: now,
        uv,
        next_uv: None,
        hourly: vec![Hour {
            at_s: now,
            temp,
            sky,
            aqi,
        }],
        daily: vec![],
    })
}

impl Report {
    pub(crate) fn label_override(&self) -> Option<&str> {
        // A fixed URL does not follow changes to the panel's selected city.
        self.place_name
            .as_deref()
            .or_else(|| self.daily.is_empty().then_some("—"))
    }
}

impl App {
    pub fn clear_weather(&mut self) {
        self.forecast.source = Source::Unconfigured;
        self.set_forecast(None);
    }

    pub fn check_weather(&self, config: &Config, data: &Value) -> bool {
        if !config.valid()
            || config.kind == Kind::Off
            || (config.follows_city() && self.screen.prefs.location.coordinates().is_none())
        {
            return false;
        }
        // Permit setup before city selection. Do not silently adopt the relay's city.
        let mut city = self.screen.prefs.location;
        if city.key().is_none() && config.kind != Kind::Json {
            city = Selection::from_key(data["city"].as_str().unwrap_or_default());
        }
        matches!(
            self.state_for_city(city, config, Some(Ok(data))),
            State::Ready(_)
        )
    }

    pub(super) fn provider_state(
        &self,
        config: &Config,
        message: Option<Result<&Value, ()>>,
    ) -> State {
        self.state_for_city(self.screen.prefs.location, config, message)
    }

    fn state_for_city(
        &self,
        city: Selection,
        config: &Config,
        message: Option<Result<&Value, ()>>,
    ) -> State {
        if config.follows_city()
            && city.coordinates().is_none()
            && (city.key().is_some() || config.query.is_empty())
        {
            return State::NoCity;
        }
        let now = self.outdoor_utc();
        if matches!(
            config.kind,
            Kind::Off | Kind::OpenMeteo | Kind::OpenMeteoDirect
        ) {
            return State::from_feed(city, now, message);
        }
        let Some(now) = now else {
            return State::NoClock;
        };
        let data = match message {
            None => return State::Loading,
            Some(Err(())) => return State::Offline,
            Some(Ok(data)) => data,
        };
        if config.kind.named_forecast() && city.key().is_some() {
            return super::timeline::parse(config.kind, city, now, data)
                .map_or(State::Error, |report| State::Ready(Box::new(report)));
        }
        // Old MET profiles can carry coordinates but no time zone.
        if config.kind.supports_legacy_city() {
            let selected_name = (config.follows_city() && city.coordinates().is_some())
                .then(|| city.label(self.screen.prefs.locale));
            let report = if config.kind == Kind::Json {
                mapped(city, &config.fields, now, data).map(|mut report| {
                    if report.place_name.is_none() {
                        report.place_name = selected_name.map(str::to_owned);
                    }
                    report
                })
            } else {
                super::named::current(config, city, selected_name, now, data)
            };
            return report.map_or(State::Error, |report| State::Ready(Box::new(report)));
        }
        // A self-hosted relay can also serve the full existing Open-Meteo contract.
        if data["source"] != "local_v1" {
            return State::from_feed(city, Some(now), Some(Ok(data)));
        }
        let mut local = data.clone();
        local["source"] = if city.place_id().is_some() {
            "open_meteo_geo_v1"
        } else if data.get("place_name").is_some() {
            "open_meteo_place_v1"
        } else {
            "open_meteo_v1"
        }
        .into();
        State::from_feed(city, Some(now), Some(Ok(&local)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn named_provider_uses_the_selected_city_label() {
        let mut nav = App::co2();
        nav.sync_display_time(Some(1_797_411_600));
        let city = Selection::from_key("America/New_York");
        for (kind, data) in [
            (
                Kind::WeatherApi,
                json!({"location":{"name":"New York, NY"},
                    "current":{"temp_c":5,"is_day":1,"condition":{"code":1000}}}),
            ),
            (
                Kind::OpenWeather,
                json!({"cod":200,"name":"New York, NY",
                    "main":{"temp":5},"weather":[{"icon":"01d"}]}),
            ),
        ] {
            let config = Config {
                kind,
                api_key: "test-key".into(),
                query: "New York".into(),
                ..Default::default()
            };
            // Without a city an unusual provider name only hides the label.
            nav.screen.prefs.location = Selection::default();
            assert!(!nav.check_weather(&config, &data));
            let State::Ready(report) = nav.provider_state(&config, Some(Ok(&data))) else {
                panic!("an invalid place name must not reject the report");
            };
            assert_eq!(report.place_name, None);

            nav.screen.prefs.location = city;
            assert!(nav.check_weather(&config, &data));
            let State::Ready(report) = nav.provider_state(&config, Some(Ok(&data))) else {
                panic!("valid weather should use the selected city label");
            };
            assert_eq!(
                report.place_name.as_deref(),
                Some(city.label(nav.screen.prefs.locale))
            );
        }
    }

    #[test]
    fn current_only_paths_and_ranges() {
        let city = Selection::default();
        let data = json!({"now":[{"t":"-3.6","us":0,"uv":1.5,"sky":71}],"town.name":"Рязань"});
        let all = Fields {
            temperature: "now.0.t".into(),
            aqi: "/now/0/us".into(),
            uv: "now.0.uv".into(),
            sky: "now.0.sky".into(),
            name: "/town.name".into(),
        };
        let r = mapped(city, &all, 123, &data).unwrap();
        assert_eq!(r.place_name.as_deref(), Some("Рязань"));
        assert_eq!(r.hourly.len(), 1);
        assert!(r.daily.is_empty());
        assert_eq!(
            (r.hourly[0].temp, r.hourly[0].sky, r.hourly[0].aqi, r.uv),
            (-4, Sky::Snow, Some(0), Some(2))
        );
        for (k, v) in [
            ("t", json!("NaN")),
            ("t", json!(71)),
            ("us", json!(501)),
            ("uv", Value::Null),
            ("sky", json!(1.2)),
            ("sky", json!(98)),
        ] {
            let mut bad = data.clone();
            bad["now"][0][k] = v;
            assert!(mapped(city, &all, 123, &bad).is_none());
        }
        let mut fields = Fields::default();
        assert!(mapped(city, &fields, 123, &data).is_none());
        let r = mapped(city, &fields, 123, &json!({"temperature":0})).unwrap();
        assert_eq!(r.label_override(), Some("—"));
        fields.name = "=Рязань".into();
        let fixed = mapped(
            Selection::from_key("Europe/Moscow"),
            &fields,
            123,
            &json!({"temperature":0}),
        )
        .unwrap();
        assert_eq!(fixed.label_override(), Some("Рязань"));
        assert_eq!(
            (r.hourly[0].aqi, r.hourly[0].sky, r.uv),
            (None, Sky::Unknown, None)
        );
    }
}
