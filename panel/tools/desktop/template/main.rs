//! An add-on of the Local Air panel. Save this file and the simulator builds
//! it again.
use air_addon::{egui, Addon, Data, Kind, Manifest, Setting, TOP};
use egui::{pos2, Align2, Color32, FontId, Ui};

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
            settings: vec![Setting {
                key: "count".into(),
                title: "Count taps".into(),
                kind: Kind::Toggle(true),
            }],
        }
    }

    fn screen(&mut self, _: usize, ui: &mut Ui, data: &Data) {
        if ui.input(|i| i.pointer.any_click()) {
            self.taps += 1;
        }
        let text = if data.toggle("count") {
            format!("Taps: {}", self.taps)
        } else {
            "Hello".into()
        };
        center(ui, TOP + 300., 60., &text);
    }

    // A page of the home screen, to the left of the summary.
    fn home(&mut self, ui: &mut Ui, _: &Data) {
        center(ui, TOP + 300., 60., "My home screen");
    }

    fn saver(&mut self, ui: &mut Ui, data: &Data) {
        // The readings come in the order of the home screen.
        if let Some(reading) = data.readings.first() {
            center(
                ui,
                360.,
                160.,
                &format!("{} {}", reading.text, reading.unit),
            );
        }
    }
}

fn center(ui: &Ui, y: f32, size: f32, text: &str) {
    let font = FontId::proportional(size);
    ui.painter().text(
        pos2(360., y),
        Align2::CENTER_CENTER,
        text,
        font,
        Color32::WHITE,
    );
}

fn main() -> std::io::Result<()> {
    air_addon::run(App::default())
}
