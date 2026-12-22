//! A test add-on with what the panel alone cannot show: a chart that it
//! collects itself, its own drawing and controls that answer touches.
use air_addon::{Addon, Data, TOP};
use air_ui::color;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};
use std::{collections::VecDeque, time::Duration};

const SAMPLES: usize = 120;

#[derive(Default)]
struct Pulse {
    shown: usize,
    history: Vec<VecDeque<f32>>,
    sampled: f64,
}

impl Addon for Pulse {
    fn draw(&mut self, ui: &mut Ui, data: &Data) {
        let now = ui.input(|i| i.time);
        self.history.resize_with(data.readings.len(), VecDeque::new);
        if now - self.sampled >= 1. {
            self.sampled = now;
            for (history, reading) in self.history.iter_mut().zip(&data.readings) {
                history.extend(reading.value);
                while history.len() > SAMPLES {
                    history.pop_front();
                }
            }
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));

        let screen = Rect::from_min_size(pos2(0., TOP), vec2(720., 720. - TOP));
        if ui.allocate_rect(screen, Sense::click()).clicked() {
            self.shown += 1;
        }
        let Some(index) = self.shown.checked_rem(data.readings.len()) else {
            return;
        };
        let reading = &data.readings[index];
        let p = ui.painter();
        let text = |x, y, size, color, text: &str| {
            p.text(
                pos2(x, y),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(size),
                color,
            );
        };
        text(30., 160., 30., color::TEXT, &reading.key.to_uppercase());
        p.text(
            pos2(30., 260.),
            Align2::LEFT_CENTER,
            &reading.text,
            FontId::new(140., air_ui::text::digits()),
            color::TEXT,
        );
        text(30., 350., 30., color::TEXT, &reading.unit);

        let chart = Rect::from_min_max(pos2(30., 400.), pos2(690., 640.));
        p.rect_filled(chart, 12., Color32::from_white_alpha(12));
        let history = &self.history[index];
        let (low, high) = history
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        let span = (high - low).max(1.);
        let line: Vec<_> = history
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                pos2(
                    chart.left() + chart.width() * i as f32 / (SAMPLES - 1) as f32,
                    chart.bottom() - 20. - (chart.height() - 40.) * (v - low) / span,
                )
            })
            .collect();
        if let Some(&last) = line.last() {
            p.circle_filled(last, 7., color::ACCENT);
        }
        p.line(line, Stroke::new(4.0_f32, color::ACCENT));
        text(30., 680., 24., color::TEXT, "Tap for the next reading");
    }
}

fn main() -> std::io::Result<()> {
    air_addon::run(Pulse::default())
}
