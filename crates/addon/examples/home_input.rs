//! A home page that asks the panel for a label.
use air_addon::{Addon, Canvas, Color, Data, Keys, Manifest};

struct Label(String);

impl Addon for Label {
    fn manifest(&self) -> Manifest {
        Manifest {
            name: "Label".into(),
            home: true,
            ..Default::default()
        }
    }

    fn home(&mut self, canvas: &mut Canvas<'_>, _: &Data) {
        const NAME: u32 = 1;
        if let Some(text) = canvas.typed(NAME) {
            self.0 = text.chars().take(24).collect();
        }
        let label = if self.0.is_empty() {
            "Tap to name this room"
        } else {
            &self.0
        };
        canvas.text(
            360.,
            360.,
            canvas.fit(48., 640., label),
            Color::WHITE,
            label,
        );
        if canvas.tap().is_some() {
            canvas.ask(NAME, "Room", &self.0, Keys::Text);
        }
    }

    fn screen(&mut self, _: usize, _: &mut Canvas<'_>, _: &Data) {}
}

fn main() -> std::io::Result<()> {
    air_addon::run(Label(String::new()))
}
