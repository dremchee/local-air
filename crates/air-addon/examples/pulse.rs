//! A test add-on with what the panel alone cannot show: a chart that it
//! collects itself, its own drawing and controls that answer touches.
use air_addon::{Addon, Data, Kind, Manifest, Setting, TOP};
use air_ui::color;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};
use std::{collections::VecDeque, time::Duration};

/// The choices of the chart span and their samples, one a second.
const SPANS: [(&str, usize); 3] = [("1 min", 60), ("2 min", 120), ("5 min", 300)];

#[derive(Default)]
struct Pulse {
    shown: usize,
    history: Vec<VecDeque<f32>>,
    sampled: f64,
}

impl Pulse {
    fn sample(&mut self, ui: &Ui, data: &Data) {
        let now = ui.input(|i| i.time);
        self.history.resize_with(data.readings.len(), VecDeque::new);
        if now - self.sampled >= 1. {
            self.sampled = now;
            for (history, reading) in self.history.iter_mut().zip(&data.readings) {
                history.extend(reading.value);
                while history.len() > SPANS[SPANS.len() - 1].1 {
                    history.pop_front();
                }
            }
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
}

impl Addon for Pulse {
    fn manifest(&self) -> Manifest {
        Manifest {
            name: "Pulse".into(),
            screens: vec!["Live chart".into()],
            saver: true,
            home: true,
            settings: vec![
                Setting {
                    key: "chart".into(),
                    title: "Show the chart".into(),
                    kind: Kind::Toggle(true),
                },
                Setting {
                    key: "span".into(),
                    title: "Chart span".into(),
                    kind: Kind::Choice {
                        options: SPANS.map(|(name, _)| name.into()).into(),
                        default: 1,
                    },
                },
            ],
        }
    }

    // The page of the home screen shows the same as the screensaver.
    fn home(&mut self, ui: &mut Ui, data: &Data) {
        self.saver(ui, data);
    }

    fn saver(&mut self, ui: &mut Ui, data: &Data) {
        self.sample(ui, data);
        let shown = self.shown.checked_rem(data.readings.len());
        let Some(reading) = shown.map(|i| &data.readings[i]) else {
            return;
        };
        let name = reading.key.to_uppercase();
        for (y, font, text) in [
            (200., FontId::proportional(40.), &name),
            (
                360.,
                FontId::new(220., air_ui::text::digits()),
                &reading.text,
            ),
            (520., FontId::proportional(40.), &reading.unit),
        ] {
            let at = pos2(360., y);
            ui.painter()
                .text(at, Align2::CENTER_CENTER, text, font, color::TEXT);
        }
    }

    fn screen(&mut self, _: usize, ui: &mut Ui, data: &Data) {
        self.sample(ui, data);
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

        if !data.toggle("chart") {
            text(30., 680., 24., color::TEXT, "Tap for the next reading");
            return;
        }
        let samples = SPANS[data.choice("span").min(SPANS.len() - 1)].1;
        let chart = Rect::from_min_max(pos2(30., 400.), pos2(690., 640.));
        p.rect_filled(chart, 12., Color32::from_white_alpha(12));
        let history = &self.history[index];
        let history: Vec<f32> = history
            .iter()
            .skip(history.len().saturating_sub(samples))
            .copied()
            .collect();
        let (low, high) = history
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        let span = (high - low).max(1.);
        let line: Vec<_> = history
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                pos2(
                    chart.left() + chart.width() * i as f32 / (samples - 1) as f32,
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
