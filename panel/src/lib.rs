#![deny(unsafe_code)]
use std::error::Error;

pub mod app;
pub mod input;
pub mod locale;
pub mod outdoor;
pub mod sensor;
pub mod services;
pub mod ui;
pub mod weather_provider;
pub mod web;

// Stable imports for the Linux panel, preview tools and examples.
pub use app::mqtt::settings as mqtt_settings;
pub use app::mqtt::status as mqtt_panel;
pub use app::settings::{about, offset, reset, screen, screen::auto_light, units};
pub use app::{
    measurements::{decode, reading, Measurement},
    nav, settings, system, update, wifi,
};
pub use input::{keyboard, motion, touch};
pub use services::wifi as wifi_driver;
pub use ui::settings::{datetime, location};
pub use ui::{self as eg, history, quality, Egui, Preview};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub const SIDE: usize = 720;
pub use air_sensors::Sensor;
/// The sensor of each card, in screen order. Card positions, display.json
/// offsets and the service's indices share this order.
pub const SENSORS: [Sensor; 5] = air_offsets::ORDER;
/// The card position of a sensor.
pub fn card(sensor: Sensor) -> usize {
    SENSORS
        .iter()
        .position(|&s| s == sensor)
        .unwrap_or_default()
}
pub const KEYS: [&str; 5] = [
    SENSORS[0].key(),
    SENSORS[1].key(),
    SENSORS[2].key(),
    SENSORS[3].key(),
    SENSORS[4].key(),
];
pub type Pixel = [u8; 4];

pub(crate) fn random<const N: usize>() -> std::io::Result<[u8; N]> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| std::io::Error::other("random unavailable"))?;
    Ok(bytes)
}
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
