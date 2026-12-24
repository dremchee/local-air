//! A test add-on with what the panel alone cannot show: a chart that it
//! collects itself, its own drawing and controls that answer touches.
use air_addon::{Addon, Canvas, Color, Data, Kind, Manifest, Setting};
use std::{collections::VecDeque, time::Duration};

/// The choices of the chart span and their samples, one a second.
const SPANS: [(&str, usize); 3] = [("1 min", 60), ("2 min", 120), ("5 min", 300)];

#[derive(Default)]
struct Pulse {
    shown: usize,
    history: Vec<VecDeque<f32>>,
    sampled: Duration,
}

impl Pulse {
    fn sample(&mut self, canvas: &mut Canvas<'_>, data: &Data) {
        let second = Duration::from_secs(1);
        self.history.resize_with(data.readings.len(), VecDeque::new);
        if canvas.now().saturating_sub(self.sampled) >= second {
            self.sampled = canvas.now();
            for (history, reading) in self.history.iter_mut().zip(&data.readings) {
                history.extend(reading.value);
                while history.len() > SPANS[SPANS.len() - 1].1 {
                    history.pop_front();
                }
            }
        }
        canvas.repaint_after(second);
    }
}

impl Addon for Pulse {
    fn manifest(&self) -> Manifest {
        Manifest {
            name: "Pulse".into(),
            screens: vec!["Live chart".into()],
            saver: true,
            home: true,
            history: false,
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
    fn home(&mut self, canvas: &mut Canvas<'_>, data: &Data) {
        self.saver(canvas, data);
    }

    fn saver(&mut self, canvas: &mut Canvas<'_>, data: &Data) {
        self.sample(canvas, data);
        let shown = self.shown.checked_rem(data.readings.len());
        let Some(reading) = shown.map(|i| &data.readings[i]) else {
            return;
        };
        canvas.text(360., 200., 40., Color::WHITE, &reading.key.to_uppercase());
        canvas.digits(360., 360., 220., Color::WHITE, &reading.text);
        canvas.text(360., 520., 40., Color::WHITE, &reading.unit);
    }

    fn screen(&mut self, _: usize, canvas: &mut Canvas<'_>, data: &Data) {
        self.sample(canvas, data);
        if canvas.tap().is_some() {
            self.shown += 1;
        }
        let Some(index) = self.shown.checked_rem(data.readings.len()) else {
            return;
        };
        let reading = &data.readings[index];
        let name = reading.key.to_uppercase();
        canvas.text_left(30., 160., 30., Color::WHITE, &name);
        canvas.digits(150., 260., 140., Color::WHITE, &reading.text);
        canvas.text_left(30., 350., 30., Color::WHITE, &reading.unit);
        canvas.text_left(30., 680., 24., Color::GRAY, "Tap for the next reading");
        if !data.toggle("chart") {
            return;
        }
        let samples = SPANS[data.choice("span").min(SPANS.len() - 1)].1;
        let (left, top, width, height) = (30., 400., 660., 240.);
        canvas.rect(left, top, width, height, 12., Color::FAINT);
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
                [
                    left + width * i as f32 / (samples - 1) as f32,
                    top + height - 20. - (height - 40.) * (v - low) / span,
                ]
            })
            .collect();
        if let Some(&[x, y]) = line.last() {
            canvas.circle(x, y, 7., Color::WHITE);
        }
        canvas.line(&line, 4., Color::WHITE);
    }
}

fn main() -> std::io::Result<()> {
    air_addon::run(Pulse::default())
}
