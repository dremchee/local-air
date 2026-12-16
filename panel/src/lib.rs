#![deny(unsafe_code)]
use std::error::Error;

pub mod app;
pub mod input;
pub mod locale;
pub mod outdoor;
pub mod ui;
pub mod weather_provider;
pub mod web;

// Stable imports for the Linux panel, preview tools and examples.
pub use app::{
    measurements::{decode, reading, Measurement},
    nav, system, update,
};
pub use input::{keyboard, motion, touch};
pub use ui::mqtt::{panel as mqtt_panel, settings as mqtt_settings};
pub use ui::settings::screen::auto_light;
pub use ui::settings::{about, datetime, location, offset, reset, screen, units};
pub use ui::wifi::driver as wifi_driver;
pub use ui::{self as eg, history, quality, settings, wifi, Egui};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub const SIDE: usize = 720;
pub const KEYS: [&str; 5] = ["pm25", "tvoc", "co2", "humidity", "temperature"];
pub type Pixel = [u8; 4];
