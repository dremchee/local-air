//! An add-on is a program that draws one screen of the panel with egui. The
//! panel starts it, sends it touches and readings through stdin and draws the
//! triangles it writes to stdout. Its messages for people go to stderr.
//!
//! ```no_run
//! struct Hello;
//! impl air_addon::Addon for Hello {
//!     fn draw(&mut self, ui: &mut egui::Ui, _: &air_addon::Data) {
//!         ui.label("Hello");
//!     }
//! }
//! fn main() -> std::io::Result<()> {
//!     air_addon::run(Hello)
//! }
//! ```
#![forbid(unsafe_code)]

mod run;
pub mod wire;

pub use run::run;
pub use wire::{Data, Reading};

/// The screen of an add-on. It has the whole 720 × 720 display below the
/// title, which the panel draws.
pub trait Addon {
    fn draw(&mut self, ui: &mut egui::Ui, data: &Data);
}

/// The height of the title of the panel.
pub const TOP: f32 = air_ui::layout::HEADER;
