//! The boundary between the panel and the program of an add-on. The program
//! runs in a worker process, so a crash or an endless loop there cannot stop
//! the display. [`Host`] is the side of the panel: it starts the worker, sends
//! it one turn at a time, never waits for an answer and checks every answer
//! like the files of a package. The language is the business of the worker,
//! `air-lua`. See `docs/LUA-CANVAS.md`.
mod declared;
mod host;
pub mod wire;

pub use declared::{package, Lines};
pub use host::{Event, Host, Limits};

use air_package::api2::Period;
use air_package::Value;
use air_sensors::Sensor;
use serde::{Deserialize, Serialize};

/// Messages one callback may log and their length in characters.
pub const LOGS: usize = 20;
pub const LOG: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Ok,
    Warming,
    Missing,
    Stale,
}

impl Status {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warming => "warming",
            Self::Missing => "missing",
            Self::Stale => "stale",
        }
    }
}

/// A reading in the unit of its sensor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub status: Status,
    /// Used only with [`Status::Ok`].
    pub value: Option<f64>,
}

/// Everything an add-on may know when a callback runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inputs {
    pub sensors: Vec<(Sensor, Reading)>,
    /// One value per setting, in the order of the package.
    pub settings: Vec<Value>,
    pub russian: bool,
    /// The time and date as the owner reads them, without a clock none.
    pub clock: Option<(String, String)>,
}

/// What a handler asked for and is allowed to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    /// Open the screen with this index.
    Open(usize),
    Back,
    OpenHistory {
        sensor: Sensor,
        period: Period,
    },
}

/// A message of `air.log` and the line that wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub place: String,
    pub text: String,
}

/// A tap on the target `id` at a point of its canvas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tap {
    pub screen: usize,
    pub id: String,
    pub at: [f32; 2],
}
