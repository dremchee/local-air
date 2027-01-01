//! An add-on is a program that describes screens and a screensaver of the
//! panel. The panel starts it, sends it touches and readings through stdin and
//! draws what the add-on lists on stdout with its own fonts. So an add-on has
//! only its own code. Its messages for people go to stderr.
//!
//! ```no_run
//! use air_addon::{Addon, Canvas, Color, Data, Manifest};
//!
//! struct Hello;
//! impl Addon for Hello {
//!     fn manifest(&self) -> Manifest {
//!         Manifest {
//!             name: "Hello".into(),
//!             screens: vec!["Greeting".into()],
//!             ..Default::default()
//!         }
//!     }
//!     fn screen(&mut self, _: usize, canvas: &mut Canvas<'_>, _: &Data) {
//!         canvas.text(360., 360., 60., Color::WHITE, "Hello");
//!     }
//! }
//! fn main() -> std::io::Result<()> {
//!     air_addon::run(Hello)
//! }
//! ```
#![forbid(unsafe_code)]

mod canvas;
mod run;
pub mod ui;
pub mod wire;

pub use canvas::{Canvas, Finger, Image, Shader, Tween};
pub use run::run;
pub use ui::{Area, Button};
pub use wire::{
    Align, Color, Data, Date, Draw, Font, Keys, Kind, Manifest, Metrics, Pixels, Reading, Setting,
    Sky, Touch, Weather,
};

/// A file of the add-on's own, next to its program: it stays across restarts
/// and uploads of a new version.
fn data_file() -> std::io::Result<std::path::PathBuf> {
    Ok(std::env::current_exe()?.with_extension("data"))
}

/// What [`save`] stored last, empty at first.
pub fn load() -> Vec<u8> {
    data_file().and_then(std::fs::read).unwrap_or_default()
}

/// Keep `bytes` for the next start. The memory of the CGS1 wears with
/// writing: save what the user changed, not every frame.
pub fn save(bytes: &[u8]) -> std::io::Result<()> {
    let file = data_file()?;
    let next = file.with_extension("data.next");
    std::fs::write(&next, bytes)?;
    std::fs::rename(next, file)
}

/// Drawing goes to a display of 720 × 720 points, `x` to the right and `y`
/// down.
pub trait Addon {
    /// Asked once, when the add-on starts.
    fn manifest(&self) -> Manifest;

    /// Draw a screen of the manifest. It has the display below the title,
    /// which the panel draws, [`TOP`] high.
    fn screen(&mut self, screen: usize, canvas: &mut Canvas<'_>, data: &Data);

    /// Draw the page of the home screen. The panel keeps the status line at
    /// the top, [`HOME_TOP`] high.
    fn home(&mut self, _canvas: &mut Canvas<'_>, _data: &Data) {}

    /// Draw the screensaver on the whole display.
    fn saver(&mut self, _canvas: &mut Canvas<'_>, _data: &Data) {}
}

/// The height of the title of the panel.
pub const TOP: f32 = 120.;

/// The height reserved for the status line on an add-on home page.
/// Panels through 0.2.24 clip the home page at [`TOP`] instead.
pub const HOME_TOP: f32 = 72.;
