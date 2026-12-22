//! An add-on of the Local Air panel. Save this file and the simulator builds
//! it again. The add-on lists what to draw on a display of 720 by 720 points,
//! and the panel draws it.
use air_addon::{Addon, Canvas, Color, Data, Kind, Manifest, Setting, TOP};

#[derive(Default)]
struct App {
    taps: u32,
}

impl Addon for App {
    fn manifest(&self) -> Manifest {
        Manifest {
            name: "My add-on".into(),
            screens: vec!["Hello".into()],
            saver: true,
            home: true,
            history: false,
            settings: vec![Setting {
                key: "count".into(),
                title: "Count taps".into(),
                kind: Kind::Toggle(true),
            }],
        }
    }

    fn screen(&mut self, _: usize, canvas: &mut Canvas<'_>, data: &Data) {
        if canvas.button(210., 500., 300., 90., "Tap me") {
            self.taps += 1;
        }
        let text = if data.toggle("count") {
            format!("Taps: {}", self.taps)
        } else {
            "Hello".into()
        };
        canvas.text(360., TOP + 200., 60., Color::WHITE, &text);
    }

    // A page of the home screen, to the left of the summary.
    fn home(&mut self, canvas: &mut Canvas<'_>, _: &Data) {
        canvas.text(360., TOP + 300., 60., Color::WHITE, "My home screen");
    }

    fn saver(&mut self, canvas: &mut Canvas<'_>, data: &Data) {
        // The readings come in the order of the home screen.
        if let Some(reading) = data.readings.first() {
            let value = format!("{} {}", reading.text, reading.unit);
            canvas.text(360., 360., 160., Color::WHITE, &value);
        }
    }
}

fn main() -> std::io::Result<()> {
    air_addon::run(App::default())
}
