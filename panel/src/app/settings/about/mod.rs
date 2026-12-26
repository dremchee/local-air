//! Public product information and local diagnostics. No host inspection in preview.
pub(crate) mod diagnostics;
use crate::input::geometry::Point;
use crate::locale::Key;
use crate::services::resources::{Resources, Snapshot};
use crate::{locale::Locale, SIDE};
pub use diagnostics::Diagnostic;

pub(crate) const APP: &str = concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"));

pub struct About {
    pub(crate) max_scroll: std::cell::Cell<f32>,
    pub(crate) system: String,
    pub(crate) co2: &'static str,
    pub(crate) resolution: String,
    pub(crate) crosshair: Option<Point>,
    pub(crate) readings: crate::app::measurements::Readings,
    pub(crate) samples: [diagnostics::Sample; crate::KEYS.len()],
    pub(crate) resources: Resources,
    pub(crate) diagnostics_scroll: f32,
    pub(crate) journal: crate::services::diagnostics::Journal,
}

impl Default for About {
    fn default() -> Self {
        Self {
            max_scroll: Default::default(),
            system: "Linux".to_owned(),
            co2: device_paths::vendor::Co2::S8.name(),
            resolution: format!("{SIDE} × {SIDE}"),
            crosshair: None,
            readings: Default::default(),
            samples: Default::default(),
            resources: Default::default(),
            diagnostics_scroll: 0.,
            journal: Default::default(),
        }
    }
}

impl About {
    /// Read once when the device panel starts. Never show a host name, build
    /// suffix, serial, network identifiers, or the full kernel version string.
    pub fn device() -> Self {
        let (system, co2) = crate::services::diagnostics::product_info();
        Self {
            resources: Resources::live(Snapshot::device),
            system,
            co2,
            ..Self::default()
        }
    }

    pub fn monitor_resources(&mut self, read: fn(bool) -> Option<Snapshot>) {
        self.resources = Resources::live(read);
    }

    pub(crate) fn rows<'a>(
        &'a self,
        locale: Locale,
        application: &'a str,
    ) -> [(&'static str, &'a str); 8] {
        [
            (Key::Model, "CGS1"),
            (Key::Device, "Qingping Air Monitor"),
            (Key::Manufacturer, "Qingping"),
            (Key::Application, application),
            (Key::System, self.system.as_str()),
            (Key::Processor, "Rockchip RK3128"),
            (Key::Screen, self.resolution.as_str()),
            (Key::Mode, locale.text(Key::Local)),
        ]
        .map(|(key, value)| (locale.text(key), value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_contains_only_allowlisted_product_data_in_every_language() {
        let info = About::default();
        let ru = info.rows(Locale::Ru, APP);
        assert_eq!(
            ru.map(|(_, v)| v),
            [
                "CGS1",
                "Qingping Air Monitor",
                "Qingping",
                APP,
                "Linux",
                "Rockchip RK3128",
                "720 × 720",
                "Локальный"
            ]
        );
        for locale in Locale::ALL.into_iter().skip(1) {
            let rows = info.rows(locale, APP);
            for (i, (key, value)) in rows.into_iter().enumerate() {
                assert_ne!(key, ru[i].0);
                if i == 7 {
                    assert_ne!(value, ru[i].1)
                } else {
                    assert_eq!(value, ru[i].1)
                }
            }
        }
    }
}
