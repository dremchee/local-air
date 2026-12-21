//! Public product information and local diagnostics. No host inspection in preview.
mod diagnostics;
mod view;
use crate::locale::Key;
use crate::{locale::Locale, SIDE};
pub use diagnostics::Diagnostic;

pub(crate) const APP: &str = concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"));

pub struct About {
    pub(crate) max_scroll: std::cell::Cell<f32>,
    system: String,
    co2: &'static str,
    resolution: String,
    pub(crate) crosshair: Option<egui::Pos2>,
    pub(crate) readings: crate::app::measurements::Readings,
    samples: [diagnostics::Sample; crate::KEYS.len()],
    pub(crate) journal: diagnostics::Journal,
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
            journal: Default::default(),
        }
    }
}

impl About {
    /// Read once when the device panel starts. Never show a host name, build
    /// suffix, serial, network identifiers, or the full kernel version string.
    pub fn device() -> Self {
        let co2 = std::fs::read_to_string("/data/etc/setting.ini")
            .ok()
            .and_then(|ini| device_paths::vendor::Co2::from_settings(&ini))
            .map_or("—", device_paths::vendor::Co2::name);
        let mut info = Self {
            co2,
            ..Self::default()
        };
        if let Ok(release) = std::fs::read_to_string("/proc/sys/kernel/osrelease") {
            if let Some(version) = kernel_version(&release) {
                info.system = format!("Linux {version}");
            }
        }
        info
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

fn kernel_version(release: &str) -> Option<&str> {
    let version = release.trim().split(['-', '+']).next()?;
    let mut fields = version.split('.');
    ((2..=3).contains(&fields.clone().count())
        && fields.all(|s| (1..=4).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())))
    .then_some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_short_numeric_release_reaches_the_screen() {
        assert_eq!(
            kernel_version("3.10.104-board-test+local\n"),
            Some("3.10.104")
        );
        assert_eq!(kernel_version("6.8+custom"), Some("6.8"));
        for malformed in [
            "",
            "3",
            "3..1",
            "3.10.12345",
            "3.10.1.2",
            "3.10.1 host",
            "Linux 3.10.104",
            "3.10\nsecret",
        ] {
            assert_eq!(kernel_version(malformed), None);
        }
    }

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
