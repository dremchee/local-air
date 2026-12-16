use super::{places_path, provider_http, Outcome};
use crate::location::Selection;
use serde_json::{json, Value};

const SEARCH_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
const LIMIT: usize = 10;

pub(super) fn search(name: &str, language: &str) -> Outcome {
    let url = search_url(name, language)?;
    normalize(&provider_http::fetch(&url)?)
}

fn search_url(name: &str, language: &str) -> Result<String, ()> {
    // places_path encodes the name. Its language argument comes from the UI locale.
    if !valid_label(name)
        || !matches!(
            language,
            "ru" | "en" | "de" | "fr" | "es" | "pt" | "it" | "zh"
        )
    {
        return Err(());
    }
    let path = places_path(name, language);
    let query = path.strip_prefix("/v1/places?").ok_or(())?;
    Ok(format!("{SEARCH_URL}?{query}&count={LIMIT}"))
}

fn normalize(payload: &Value) -> Outcome {
    let payload = payload.as_object().ok_or(())?;
    if !matches!(payload.get("error"), None | Some(Value::Bool(false))) {
        return Err(());
    }
    let places: Vec<_> = match payload.get("results") {
        None => Vec::new(),
        Some(results) => results
            .as_array()
            .ok_or(())?
            .iter()
            .take(LIMIT)
            .filter_map(place)
            .collect(),
    };
    Ok(json!({"places": places}))
}

fn place(row: &Value) -> Option<Value> {
    let id = u32::try_from(row.get("id")?.as_u64()?).ok()?;
    let zone = row.get("timezone")?.as_str()?;
    let name = row.get("name")?.as_str()?;
    let country = row.get("country_code")?.as_str()?;
    let latitude = row.get("latitude")?.as_f64()?;
    let longitude = row.get("longitude")?.as_f64()?;
    if id == 0
        || Selection::geographic_zone(zone).is_none()
        || !valid_label(name)
        || country.len() != 2
        || !country.bytes().all(|byte| byte.is_ascii_uppercase())
        || !(-90.0..=90.0).contains(&latitude)
        || !(-180.0..=180.0).contains(&longitude)
    {
        return None;
    }
    let region = row["admin1"]
        .as_str()
        .filter(|region| valid_label(region))
        .unwrap_or("");
    Some(
        json!({"id": id, "zone": zone, "name": name, "country": country,
        "region": region, "latitude": latitude, "longitude": longitude}),
    )
}

fn valid_label(label: &str) -> bool {
    label.trim() == label
        && label.chars().count() <= 48
        && label.chars().any(char::is_alphabetic)
        && !label.chars().any(|c| {
            c.is_control()
                || (c.is_whitespace() && c != ' ')
                || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ryazan() -> Value {
        json!({"id": 500096, "name": "Рязань", "latitude": 54.62696, "longitude": 39.70415,
            "timezone": "Europe/Moscow", "country_code": "RU", "admin1": "Рязанская область",
            "country": "Россия"})
    }

    #[test]
    fn uses_fixed_https_endpoint_and_encodes_name() {
        assert_eq!(
            search_url("Нью York &+/?%=#", "ru"),
            Ok(concat!(
                "https://geocoding-api.open-meteo.com/v1/search",
                "?name=%D0%9D%D1%8C%D1%8E%20York%20%26%2B%2F%3F%25%3D%23&language=ru&count=10"
            )
            .to_owned())
        );
        assert!(search_url("Москва", "ru&count=100").is_err());
    }

    #[test]
    fn validates_rows_and_normalizes_optional_region() {
        let original = ryazan();
        let mut rows = vec![original.clone(), json!(false)];
        for (key, invalid) in [
            ("id", json!(0)),
            ("id", json!(4294967296_u64)),
            ("id", json!(500096.0)),
            ("timezone", json!("Etc/UTC")),
            ("name", json!("Ря\u{202e}зань")),
            ("country_code", json!("ru")),
            ("latitude", json!(90.1)),
            ("longitude", json!("39.70")),
        ] {
            let mut row = original.clone();
            row[key] = invalid;
            rows.push(row);
        }
        let mut second = original;
        second["id"] = json!(12);
        second["admin1"] = json!("unsafe\nregion");
        rows.push(second.clone());
        let mut expected = json!({"id": 500096, "zone": "Europe/Moscow", "name": "Рязань", "country": "RU",
            "region": "Рязанская область", "latitude": 54.62696, "longitude": 39.70415});
        let mut fallback = expected.clone();
        fallback["id"] = json!(12);
        fallback["region"] = json!("");
        // The upstream limit also bounds the number of rows examined locally.
        assert_eq!(
            normalize(&json!({"results": rows})),
            Ok(json!({"places": [expected]}))
        );
        assert_eq!(
            normalize(&json!({"results": [second]})),
            Ok(json!({"places": [fallback]}))
        );
        expected["region"] = json!("");
        let mut no_region = ryazan();
        no_region.as_object_mut().unwrap().remove("admin1");
        assert_eq!(place(&no_region), Some(expected));
    }

    #[test]
    fn online_city_zones_are_independent_of_clock_menu_entries() {
        let mut row = ryazan();
        for zone in [
            "Europe/Paris",
            "Europe/Berlin",
            "Asia/Kathmandu",
            "America/Argentina/Cordoba",
            "Australia/Eucla",
        ] {
            row["timezone"] = json!(zone);
            assert_eq!(place(&row).unwrap()["zone"], zone);
        }
        for zone in [
            "Europe/paris",
            "Europe/Unknown",
            "Europe/../Paris",
            "Etc/UTC",
            "right/Europe/Paris",
            "CET",
            "/Europe/Paris",
        ] {
            row["timezone"] = json!(zone);
            assert!(place(&row).is_none());
        }
    }

    #[test]
    fn distinguishes_no_results_from_invalid_responses() {
        let empty = Ok(json!({"places": []}));
        assert_eq!(normalize(&json!({"generationtime_ms": 0.2})), empty);
        assert_eq!(normalize(&json!({"results": []})), empty);
        for payload in [json!(null), json!({"results": {}}), json!({"error": true})] {
            assert!(normalize(&payload).is_err());
        }
    }

    #[test]
    #[ignore = "requires public HTTPS access to Open-Meteo"]
    fn live_ryazan_search() {
        let result = search("Рязань", "ru").expect("public geocoding response");
        let ryazan = result["places"]
            .as_array()
            .unwrap()
            .iter()
            .find(|place| place["id"] == 500096)
            .expect("Ryazan must be in the search results");
        assert_eq!(ryazan["name"], "Рязань");
        assert_eq!(ryazan["zone"], "Europe/Moscow");
        assert_eq!(ryazan["country"], "RU");
        assert!((54.5..54.8).contains(&ryazan["latitude"].as_f64().unwrap()));
        assert!((39.5..39.9).contains(&ryazan["longitude"].as_f64().unwrap()));
    }
}
