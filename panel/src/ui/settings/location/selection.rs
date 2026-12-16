use crate::{
    datetime::ZONES,
    locale::{Key, Locale},
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

const MAX_CHARS: usize = 48;
const MICRO: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    zone: Option<&'static str>,
    place: Option<Place>,
    microdegrees: Option<(i32, i32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    id: u32,
    len: u8,
    bytes: [u8; MAX_CHARS * 4],
}

pub(super) fn valid_name(name: &str) -> bool {
    name.len() <= MAX_CHARS * 4
        && name.chars().count() <= MAX_CHARS
        && name.trim() == name
        && name.chars().any(char::is_alphanumeric)
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' |
            '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
}

// Single-city labels only. Coordinates from IANA tzdb zone.tab, except
// Moscow, New York and Kathmandu (the weather relay) and Beijing (GeoNames 1816670).
// The display label can differ from the IANA zone name.
pub(super) fn catalogue_coordinates(key: Key) -> Option<(f64, f64)> {
    Some(match key {
        Key::CityLosAngeles => (34.0522, -118.2428),
        Key::CityTijuana => (32.5333, -117.0167),
        Key::CityChihuahua => (28.6333, -106.0833),
        Key::CityDenver => (39.7392, -104.9842),
        Key::CityChicago => (41.85, -87.65),
        Key::CityMexicoCity => (19.4, -99.15),
        Key::CityBogota => (4.6, -74.0833),
        Key::CityNewYork => (40.71, -74.01),
        Key::CityManaus => (-3.1333, -60.0167),
        Key::CitySantiago => (-33.45, -70.6667),
        Key::CityBuenosAires => (-34.6, -58.45),
        Key::CityMontevideo => (-34.9092, -56.2125),
        Key::CityCasablanca => (33.65, -7.5833),
        Key::CityBelgrade => (44.8333, 20.5),
        Key::CityBrussels => (50.8333, 4.3333),
        Key::CitySarajevo => (43.8667, 18.4167),
        Key::CityWindhoek => (-22.5667, 17.1),
        Key::CityBrazzaville => (-4.2667, 15.2833),
        Key::CityAmman => (31.95, 35.9333),
        Key::CityAthens => (37.9667, 23.7167),
        Key::CityBeirut => (33.8833, 35.5),
        Key::CityCairo => (30.05, 31.25),
        Key::CityHelsinki => (60.1667, 24.9667),
        Key::CityJerusalem => (31.7806, 35.2239),
        Key::CityMinsk => (53.9, 27.5667),
        Key::CityHarare => (-17.8333, 31.05),
        Key::CityBaghdad => (33.35, 44.4167),
        Key::CityMoscow => (55.75, 37.62),
        Key::CityKuwait => (29.3333, 47.9833),
        Key::CityNairobi => (-1.2833, 36.8167),
        Key::CityTehran => (35.6667, 51.4333),
        Key::CityBaku => (40.3833, 49.85),
        Key::CityTbilisi => (41.7167, 44.8167),
        Key::CityYerevan => (40.1833, 44.5),
        Key::CityDubai => (25.3, 55.3),
        Key::CityKabul => (34.5167, 69.2),
        Key::CityKarachi => (24.8667, 67.05),
        Key::CityOral => (51.2167, 51.35),
        Key::CityYekaterinburg => (56.85, 60.6),
        Key::CityKolkata => (22.5333, 88.3667),
        Key::CityKathmandu => (27.72, 85.32),
        Key::CityAlmaty => (43.25, 76.95),
        Key::CityYangon => (16.7833, 96.1667),
        Key::CityKrasnoyarsk => (56.0167, 92.8333),
        Key::CityBangkok => (13.75, 100.5167),
        Key::CityBeijing => (39.9075, 116.39723),
        Key::CityHongKong => (22.2833, 114.15),
        Key::CityIrkutsk => (52.2667, 104.3333),
        Key::CityKualaLumpur => (3.1667, 101.7),
        Key::CityPerth => (-31.95, 115.85),
        Key::CityTaipei => (25.05, 121.5),
        Key::CitySeoul => (37.55, 126.9667),
        Key::CityYakutsk => (62.0, 129.6667),
        Key::CityAdelaide => (-34.9167, 138.5833),
        Key::CityDarwin => (-12.4667, 130.8333),
        Key::CityBrisbane => (-27.4667, 153.0333),
        Key::CityHobart => (-42.8833, 147.3167),
        Key::CityVladivostok => (43.1667, 131.9333),
        Key::CityMagadan => (59.5667, 150.8),
        Key::CityAuckland => (-36.8667, 174.7667),
        _ => return None,
    })
}

impl Selection {
    pub fn from_key(key: &str) -> Self {
        Self {
            zone: ZONES.iter().find(|zone| zone.0 == key).map(|zone| zone.0),
            ..Self::default()
        }
    }

    // Online results carry a city ID. They are independent of the fixed
    // clock menu, whose indexes are part of the saved device profile.
    pub(crate) fn geographic_zone(key: &str) -> Option<&'static str> {
        match key.split_once('/')?.0 {
            "Africa" | "America" | "Antarctica" | "Arctic" | "Asia" | "Atlantic" | "Australia"
            | "Europe" | "Indian" | "Pacific" => (),
            _ => return None,
        }
        let (name, _) = jiff_tzdb::get(key)?;
        // The database also accepts case-insensitive queries. The relay
        // and the saved profile both require an exact identifier.
        (name == key).then_some(name)
    }

    pub fn named(zone: &str, id: u32, name: &str) -> Option<Self> {
        let mut city = Self {
            zone: Some(Self::geographic_zone(zone)?),
            ..Self::default()
        };
        if id == 0 || !valid_name(name) {
            return None;
        }
        let mut bytes = [0; MAX_CHARS * 4];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        city.place = Some(Place {
            id,
            len: name.len() as u8,
            bytes,
        });
        Some(city)
    }

    pub fn with_coordinates(mut self, lat: f64, lon: f64) -> Option<Self> {
        self.zone?;
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return None;
        }
        self.microdegrees = Some(((lat * MICRO).round() as i32, (lon * MICRO).round() as i32));
        Some(self)
    }

    pub fn coordinates(self) -> Option<(f64, f64)> {
        if let Some((lat, lon)) = self.microdegrees {
            return Some((lat as f64 / MICRO, lon as f64 / MICRO));
        }
        if let Some(id) = self.place_id() {
            // Only the legacy Ryazan record has a known point in the weather relay.
            return (id == 500096 && self.zone == Some("Europe/Moscow"))
                .then_some((54.62696, 39.70415));
        }
        catalogue_coordinates(self.catalogue_key())
    }

    fn catalogue_key(&self) -> Key {
        ZONES
            .iter()
            .find(|zone| Some(zone.0) == self.zone)
            .map_or(Key::LocationUnset, |zone| zone.1)
    }

    pub fn key(self) -> Option<&'static str> {
        self.zone
    }

    pub fn place_id(self) -> Option<u32> {
        self.place.map(|place| place.id)
    }

    pub fn label(&self, locale: Locale) -> &str {
        if let Some(place) = &self.place {
            return std::str::from_utf8(&place.bytes[..place.len as usize])
                .expect("copied UTF-8 name");
        }
        locale.text(self.catalogue_key())
    }

    fn restore(key: &str) -> Option<Self> {
        if let Some(encoded) = key.strip_prefix("coords:") {
            let mut fields = encoded.splitn(3, ':');
            let lat = fields.next()?.parse::<i32>().ok()?;
            let lon = fields.next()?.parse::<i32>().ok()?;
            return Self::restore_city(fields.next()?)?
                .with_coordinates(lat as f64 / MICRO, lon as f64 / MICRO);
        }
        Self::restore_city(key)
    }

    fn restore_city(key: &str) -> Option<Self> {
        let Some(encoded) = key.strip_prefix("geo:") else {
            return Some(Self::from_key(key));
        };
        let mut fields = encoded.splitn(3, ':');
        let id = fields.next()?.parse().ok()?;
        Self::named(fields.next()?, id, fields.next()?)
    }
}

impl Serialize for Selection {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Some(zone) = self.zone else {
            return serializer.serialize_none();
        };
        let prefix = self
            .microdegrees
            .map_or_else(String::new, |(lat, lon)| format!("coords:{lat}:{lon}:"));
        if let Some(id) = self.place_id() {
            serializer.collect_str(&format_args!(
                "{prefix}geo:{id}:{zone}:{}",
                self.label(Locale::En)
            ))
        } else {
            serializer.collect_str(&format_args!("{prefix}{zone}"))
        }
    }
}

impl<'de> Deserialize<'de> for Selection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = Option::<String>::deserialize(deserializer)?;
        Ok(key.as_deref().and_then(Self::restore).unwrap_or_default())
    }
}

#[test]
fn validate_saved_city() {
    let zone = "Europe/Moscow";
    assert!(Selection::named(zone, 1, &"𐐀".repeat(48)).is_some());
    for name in ["", " ", "а\nб", "а\u{202e}б", "а\u{2066}б", &"ю".repeat(49)] {
        assert!(Selection::named(zone, 1, name).is_none());
    }
    for key in [
        "geo:0:Europe/Moscow:Москва",
        "geo:1:Invalid:City",
        "geo:3:Europe/Moscow:",
        "geo:1",
    ] {
        let city: Selection = serde_json::from_value(serde_json::json!(key)).unwrap();
        assert_eq!(city, Selection::default());
    }
}

#[test]
fn coordinates_round_trip() {
    let city = Selection::named("Europe/Moscow", 500095, "Рязань: область").unwrap();
    assert_eq!(city.coordinates(), None);
    for (lat, lon) in [
        (f64::NAN, 0.),
        (0., f64::INFINITY),
        (-90.0000001, 0.),
        (0., 181.),
    ] {
        assert!(city.with_coordinates(lat, lon).is_none());
    }
    for item in [city, Selection::from_key("Europe/Moscow")] {
        let located = item.with_coordinates(-12.3456789, 180.).unwrap();
        assert_eq!(located.coordinates(), Some((-12.345679, 180.)));
        let saved = serde_json::to_string(&located).unwrap();
        assert_eq!(serde_json::from_str::<Selection>(&saved).unwrap(), located);
    }
    assert!(Selection::restore("coords:90000001:0:Europe/Moscow").is_none());
}

#[test]
fn legacy_coordinates() {
    for (key, expected) in [
        (
            "geo:500096:Europe/Moscow:Рязань",
            Some((54.62696, 39.70415)),
        ),
        ("geo:500095:Europe/Moscow:Рязань", None),
        ("Europe/Moscow", Some((55.75, 37.62))),
        ("Asia/Shanghai", Some((39.9075, 116.39723))),
        ("Europe/London", None),
        ("Pacific/Majuro", None),
    ] {
        let city = Selection::restore(key).unwrap();
        assert_eq!(city.coordinates(), expected);
        assert_eq!(serde_json::to_value(city).unwrap(), key);
    }
}
