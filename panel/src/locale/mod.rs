//! Strings refer only to UI copy. SSIDs, arbitrary device data and passwords
//! never enter this catalogue. Persist stable language tags, not menu indices.
use serde::{Deserialize, Serialize};
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Locale {
    #[default]
    #[serde(rename = "ru")]
    Ru,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "de")]
    De,
    #[serde(rename = "fr")]
    Fr,
    #[serde(rename = "es")]
    Es,
    #[serde(rename = "pt")]
    Pt,
    #[serde(rename = "it")]
    It,
    #[serde(rename = "zh-Hans")]
    ZhHans,
    #[serde(rename = "zh-Hant")]
    ZhHant,
}

impl Locale {
    pub const ALL: [Self; 9] = [
        Self::Ru,
        Self::En,
        Self::De,
        Self::Fr,
        Self::Es,
        Self::Pt,
        Self::It,
        Self::ZhHans,
        Self::ZhHant,
    ];
    pub fn name(self) -> &'static str {
        [
            "Русский",
            "English",
            "Deutsch",
            "Français",
            "Español",
            "Português",
            "Italiano",
            "简体中文",
            "繁體中文",
        ][self as usize]
    }
    pub fn chinese(self) -> bool {
        matches!(self, Self::ZhHans | Self::ZhHant)
    }
    pub fn text(self, key: Key) -> &'static str {
        key.translations()[self as usize]
    }
    pub fn weekday(self, index: usize) -> &'static str {
        [
            ["ПН", "ВТ", "СР", "ЧТ", "ПТ", "СБ", "ВС"],
            ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"],
            ["MO", "DI", "MI", "DO", "FR", "SA", "SO"],
            ["LUN", "MAR", "MER", "JEU", "VEN", "SAM", "DIM"],
            ["LUN", "MAR", "MIÉ", "JUE", "VIE", "SÁB", "DOM"],
            ["SEG", "TER", "QUA", "QUI", "SEX", "SÁB", "DOM"],
            ["LUN", "MAR", "MER", "GIO", "VEN", "SAB", "DOM"],
            ["周一", "周二", "周三", "周四", "周五", "周六", "周日"],
            ["週一", "週二", "週三", "週四", "週五", "週六", "週日"],
        ][self as usize][index]
    }
    pub fn date(self, t: time::OffsetDateTime, year: bool) -> String {
        let d = t.day();
        let m = t.month() as u8;
        let y = t.year();
        let short = match self {
            Self::En | Self::ZhHans | Self::ZhHant => format!("{m:02}/{d:02}"),
            Self::De | Self::Ru => format!("{d:02}.{m:02}"),
            _ => format!("{d:02}/{m:02}"),
        };
        if !year {
            return short;
        }
        match self {
            Self::ZhHans | Self::ZhHant => format!("{y}/{short}"),
            Self::De | Self::Ru => format!("{short}.{y}"),
            _ => format!("{short}/{y}"),
        }
    }
}

// One declaration per key. A missing language or duplicate identifier is a
// compile error. Russian is a translation like any other, never a lookup key.
macro_rules! catalog {
    ($( $name:ident => $row:expr, )+) => {
        #[derive(Debug,Clone,Copy,PartialEq,Eq)]
        pub enum Key { $( $name, )+ }
        impl Key {
            fn translations(self) -> &'static [&'static str; Locale::ALL.len()] {
                match self { $(Self::$name => &$row,)+ }
            }
            #[cfg(test)]
            const ALL: &'static [Self] = &[$(Self::$name,)+];
        }
    };
}
include!("catalog.rs");

#[test]
fn translations_preserve_every_placeholder() {
    fn placeholders(s: &str) -> Vec<&str> {
        let mut keys = s
            .split('{')
            .skip(1)
            .map(|p| p.split_once('}').unwrap().0)
            .collect::<Vec<_>>();
        keys.sort_unstable();
        keys
    }
    for &key in Key::ALL {
        let expected = placeholders(Locale::Ru.text(key));
        for locale in Locale::ALL {
            let text = locale.text(key);
            assert_eq!(text.is_empty(), key == Key::Empty, "{locale:?} {key:?}");
            assert_eq!(placeholders(text), expected, "{locale:?} {key:?}");
        }
    }
}
