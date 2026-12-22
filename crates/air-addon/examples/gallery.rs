//! The controls of `air_addon::ui`, one screen for each group.
use air_addon::{ui, Addon, Area, Button, Canvas, Data, Manifest};

#[derive(Default)]
struct Gallery {
    on: bool,
    span: usize,
    picked: usize,
    asking: bool,
    offset: f32,
}

impl Addon for Gallery {
    fn manifest(&self) -> Manifest {
        Manifest {
            name: "Gallery".into(),
            screens: vec!["Controls".into(), "List".into()],
            ..Default::default()
        }
    }

    fn screen(&mut self, screen: usize, canvas: &mut Canvas<'_>, _data: &Data) {
        let mut page = Area::page();
        if screen == 1 {
            canvas.list(page, 12, &mut self.offset, |canvas, i, row| {
                if canvas.check_row(row, &format!("Choice {}", i + 1), self.picked == i) {
                    self.picked = i;
                }
            });
            return;
        }
        if self.asking {
            let buttons = [("Cancel", Button::Secondary), ("Delete", Button::Destructive)];
            let body = "All samples of this add-on will be removed from the device.";
            if canvas.dialog("Delete the history?", body, buttons).is_some() {
                self.asking = false;
            }
            return;
        }
        canvas.switch_row(page.take_top(ui::ROW), "Sound", &mut self.on);
        canvas.segmented(page.take_top(ui::ROW), &["Day", "Week", "Month"], &mut self.span);
        canvas.info_row(page.take_top(ui::ROW), "Address", "192.168.1.20");
        canvas.link_row(page.take_top(ui::ROW), "Network", "Home");
        let [left, right] = page.take_bottom(ui::ROW).columns();
        if canvas.action(left, Button::Destructive, "Delete") {
            self.asking = true;
        }
        canvas.action(right, Button::Primary, "Done");
    }
}

fn main() -> std::io::Result<()> {
    air_addon::run(Gallery::default())
}
