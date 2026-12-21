//! Sensor protocols and serial transport for the CGS1.
pub mod indices;
pub mod pm25;
pub mod s8;
pub mod scd30;
pub mod trh;
pub mod tvoc;
pub mod uart;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Co2Reading {
    pub raw_ppm: u16,
    pub ppm: f32,
}
