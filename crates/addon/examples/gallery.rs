//! The controls of `air_addon::ui`, one screen for each group.
use air_addon::{ui, Addon, Area, Button, Canvas, Color, Data, Keys, Manifest, Tween};
use std::time::Duration;

#[derive(Default)]
struct Gallery {
    on: bool,
    span: usize,
    picked: usize,
    asking: bool,
    offset: f32,
    bar: Tween,
    /// What was typed for the network.
    name: String,
}

impl Addon for Gallery {
    fn manifest(&self) -> Manifest {
        Manifest {
            name: "Gallery".into(),
            screens: vec!["Controls".into(), "List".into(), "Today".into()],
            history: true,
            ..Default::default()
        }
    }

    fn screen(&mut self, screen: usize, canvas: &mut Canvas<'_>, data: &Data) {
        let mut page = Area::page();
        if screen == 2 {
            today(canvas, page, data);
            return;
        }
        if canvas.route() == 1 {
            const NAME: u32 = 1;
            if let Some(text) = canvas.typed(NAME) {
                self.name = text.into();
            }
            if canvas.link_row(page.take_top(ui::ROW), "Name", &self.name) {
                canvas.ask(NAME, "Name", &self.name, Keys::Text);
            }
            canvas.info_row(page.take_top(ui::ROW), "Signal", "Good");
            if canvas.action(page.take_bottom(ui::ROW), Button::Secondary, "Forget") {
                canvas.back();
            }
            return;
        }
        if screen == 1 {
            canvas.list(page, 12, &mut self.offset, |canvas, i, row| {
                if canvas.check_row(row, &format!("Choice {}", i + 1), self.picked == i) {
                    self.picked = i;
                }
            });
            return;
        }
        if self.asking {
            let buttons = [
                ("Cancel", Button::Secondary),
                ("Delete", Button::Destructive),
            ];
            let body = "All samples of this add-on will be removed from the device.";
            if canvas
                .dialog("Delete the history?", body, buttons)
                .is_some()
            {
                self.asking = false;
            }
            return;
        }
        canvas.switch_row(page.take_top(ui::ROW), "Sound", &mut self.on);
        canvas.segmented(
            page.take_top(ui::ROW),
            &["Day", "Week", "Month"],
            &mut self.span,
        );
        // A bar that slides out to the chosen span.
        let line = page.take_top(8.);
        let width = line.width * (self.span + 1) as f32 / 3.;
        let width = canvas.ease(&mut self.bar, width, Duration::from_millis(250));
        canvas.rect(line.x, line.y, width, line.height, 4., Color::WHITE);
        canvas.info_row(page.take_top(ui::ROW), "Address", "192.168.1.20");
        if canvas.link_row(page.take_top(ui::ROW), "Network", "Home") {
            canvas.open(1, "Network");
        }
        let [left, right] = page.take_bottom(ui::ROW).columns();
        if canvas.action(left, Button::Destructive, "Delete") {
            self.asking = true;
        }
        canvas.action(right, Button::Primary, "Done");
    }
}

/// The weather outside and a day of CO₂.
fn today(canvas: &mut Canvas<'_>, mut page: Area, data: &Data) {
    let outside = data.weather.as_ref();
    let value = outside.map(|w| format!("{:.0}°", w.temp));
    let city = outside.map_or("Outside", |w| w.city.as_str());
    canvas.info_row(
        page.take_top(ui::ROW),
        city,
        value.as_deref().unwrap_or("--"),
    );
    let Some((_, day)) = data.history.iter().find(|(key, _)| key == "co2") else {
        return;
    };
    let top = day.iter().flatten().fold(1000_f32, |top, &v| top.max(v));
    let width = page.width / day.len().max(1) as f32;
    for (i, value) in day.iter().enumerate() {
        if let Some(value) = value {
            let height = page.height * value / top;
            let x = page.x + width * i as f32;
            let y = page.y + page.height - height;
            canvas.rect(x, y, width - 2., height, 2., Color::WHITE);
        }
    }
}

fn main() -> std::io::Result<()> {
    air_addon::run(Gallery::default())
}
