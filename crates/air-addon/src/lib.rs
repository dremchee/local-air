//! An add-on is a program that draws screens and a screensaver of the panel
//! with egui. The panel starts it, sends it touches and readings through stdin
//! and draws the triangles it writes to stdout. Its messages for people go to stderr.
//!
//! ```no_run
//! struct Hello;
//! impl air_addon::Addon for Hello {
//!     fn manifest(&self) -> air_addon::Manifest {
//!         air_addon::Manifest {
//!             name: "Hello".into(),
//!             screens: vec!["Greeting".into()],
//!             ..Default::default()
//!         }
//!     }
//!     fn screen(&mut self, _: usize, ui: &mut egui::Ui, _: &air_addon::Data) {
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

/// The versions of egui and the UI kit the panel is built with.
pub use air_ui;
pub use egui;
pub use run::run;
pub use wire::{Data, Kind, Manifest, Reading, Setting};

pub trait Addon {
    /// Asked once, when the add-on starts.
    fn manifest(&self) -> Manifest;

    /// Draw a screen of the manifest. It has the 720 × 720 display below the
    /// title, which the panel draws.
    fn screen(&mut self, screen: usize, ui: &mut egui::Ui, data: &Data);

    /// Draw the page of the home screen. The panel keeps the status line at
    /// the top, [`TOP`] high.
    fn home(&mut self, _ui: &mut egui::Ui, _data: &Data) {}

    /// Draw the screensaver on the whole display.
    fn saver(&mut self, _ui: &mut egui::Ui, _data: &Data) {}
}

/// The height of the title of the panel.
pub const TOP: f32 = air_ui::layout::HEADER;
