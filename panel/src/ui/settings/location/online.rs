use super::{search::folded, selection::valid_name, Editor, Key, Locale, Selection, LIST, ZONES};
use serde_json::Value;
use std::sync::Mutex;

// A navigation reset can replace the editor while a lookup is still in flight.
static NEXT_TICKET: Mutex<u64> = Mutex::new(0);

#[derive(Default)]
pub(super) struct Lookup {
    pending: Option<u64>,
    language: Option<&'static str>,
    pub status: Option<Key>,
    pub extra_rows: usize,
    pub results: Vec<ResultRow>,
}

pub(super) struct ResultRow {
    row: usize,
    pub city: Selection,
    pub detail: String,
}

impl ResultRow {
    fn parse(value: &Value) -> Option<Self> {
        let city = Selection::named(
            value["zone"].as_str()?,
            value["id"].as_u64()?.try_into().ok()?,
            value["name"].as_str()?,
        )?;
        let city = match (value.get("latitude"), value.get("longitude")) {
            (None, None) => city,
            (Some(lat), Some(lon)) => city.with_coordinates(lat.as_f64()?, lon.as_f64()?)?,
            _ => return None,
        };
        let country = value["country"].as_str()?;
        if country.len() != 2 || !country.bytes().all(|c| c.is_ascii_uppercase()) {
            return None;
        }
        let detail = match value["region"].as_str() {
            Some(region) if valid_name(region) => format!("{region}, {country}"),
            _ => country.to_owned(),
        };
        Some(Self {
            row: 0,
            city,
            detail,
        })
    }
}

impl Editor {
    pub(super) fn searching(&self) -> bool {
        self.search
            .online
            .as_ref()
            .is_some_and(|lookup| lookup.pending.is_some())
    }

    pub(super) fn online_at(&self, row: usize) -> Option<&ResultRow> {
        self.search
            .online
            .as_ref()?
            .results
            .iter()
            .find(|place| place.row == row)
    }

    pub(super) fn submit_query(&mut self, locale: Locale) {
        let mut next = NEXT_TICKET.lock().unwrap();
        *next += 1;
        let language = match locale {
            Locale::Ru => "ru",
            Locale::En => "en",
            Locale::De => "de",
            Locale::Fr => "fr",
            Locale::Es => "es",
            Locale::Pt => "pt",
            Locale::It => "it",
            Locale::ZhHans | Locale::ZhHant => "zh",
        };
        self.search.online = Some(Lookup {
            pending: Some(*next),
            language: Some(language),
            ..Default::default()
        });
    }

    pub fn take_query(&mut self) -> Option<(u64, String, &'static str)> {
        let lookup = self.search.online.as_mut()?;
        let language = lookup.language.take()?;
        Some((
            lookup.pending?,
            self.search.keyboard.text().trim().to_owned(),
            language,
        ))
    }

    pub fn finish_query(&mut self, ticket: u64, response: Option<&Value>) -> bool {
        let Some(lookup) = self.search.online.as_mut() else {
            return false;
        };
        if lookup.pending != Some(ticket) {
            return false;
        }
        lookup.pending = None;
        lookup.status = Some(Key::LocationLookupFailed);
        if let Some(places) = response.and_then(|v| v["places"].as_array()) {
            for mut place in places.iter().take(10).filter_map(ResultRow::parse) {
                if lookup
                    .results
                    .iter()
                    .any(|r| r.city.place_id() == place.city.place_id())
                {
                    continue;
                }
                // Enrich a catalogue match in place. Different cities can share
                // both a time zone and a name, so retain distinct geocoding IDs.
                let name = folded(place.city.label(Locale::En));
                let local = self.order.iter().position(|&index| {
                    let (zone, label, _) = ZONES[index];
                    Some(zone) == place.city.key()
                        && Locale::ALL
                            .into_iter()
                            .any(|locale| folded(locale.text(label)) == name)
                });
                place.row = match local {
                    Some(row) if !lookup.results.iter().any(|r| r.row == row) => row,
                    _ => {
                        lookup.extra_rows += 1;
                        self.order.len() + lookup.extra_rows - 1
                    }
                };
                lookup.results.push(place);
            }
            if places.is_empty() && self.order.is_empty() {
                lookup.status = Some(Key::LocationNoResults);
            } else if places.is_empty() || !lookup.results.is_empty() {
                lookup.status = None;
            }
        }
        // A release over newly loaded rows must never select an unseen place.
        if self.contact.is_some_and(|c| LIST.contains(c.start.into())) {
            self.cancel();
        }
        true
    }
}

#[test]
fn bound_results_and_drop_unsafe_regions() {
    let mut editor = Editor::default();
    editor.enable_online(true);
    editor.submit_query(Locale::ZhHant);
    let (ticket, _, lang) = editor.take_query().unwrap();
    assert_eq!(lang, "zh");
    let place =
        serde_json::json!({"id": 123, "name":"Рязань", "zone":"Europe/Moscow", "country":"RU"});
    let mut places = vec![place; 11];
    for (i, place) in places.iter_mut().enumerate() {
        place["id"] = Value::from(i + 1);
    }
    places[0]["region"] = Value::String("а".repeat(49));
    places[1]["region"] = Value::String("x\u{202e}y".into());
    places[2]["region"] = Value::String("".into());
    assert!(editor.finish_query(ticket, Some(&serde_json::json!({"places": places}))));
    let rows = &editor.search.online.as_ref().unwrap().results;
    assert_eq!(rows.len(), 10);
    assert!(rows.iter().all(|row| row.detail == "RU"));
    assert_eq!(editor.max_scroll(super::View::Results), 400.);
    editor.submit_query(Locale::En);
    editor.enable_online(false);
    assert!(editor.take_query().is_none());
}
