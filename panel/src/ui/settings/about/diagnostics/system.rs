//! The graphs and process list share a single sample of the monitor.
use super::*;
use crate::ui::widgets::fit_font;
use crate::{
    about::diagnostics::{table_top, ROW, TABLE_TOP},
    services::resources::Sort,
};

const CPU: Color32 = Color32::from_rgb(25, 221, 72);
const RAM: Color32 = Color32::from_rgb(0, 218, 238);
const DISK: Color32 = Color32::from_rgb(255, 215, 48);
const MUTED: Color32 = Color32::from_rgb(162, 167, 168);
const TRACK: Color32 = Color32::from_rgb(57, 61, 62);
const WHITE: Color32 = Color32::WHITE;
const LEFT: Align2 = Align2::LEFT_CENTER;
const RIGHT: Align2 = Align2::RIGHT_CENTER;

fn label(
    p: &Painter,
    x: f32,
    y: f32,
    align: Align2,
    text: &str,
    size: f32,
    color: Color32,
) -> Rect {
    p.text(pos2(x, y), align, text, FontId::proportional(size), color)
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

impl Egui {
    pub(super) fn system_summary(&self, app: &App, p: &Painter) {
        let data = &app.about.resources;
        let t = |key| app.screen.prefs.locale.text(key);
        fit_label(p, 30., 165., LEFT, t(Key::CpuLoad), WHITE, 460.);
        label(p, 690., 165., RIGHT, &data.cpu(), 46., CPU);
        p.rect_filled(rect(30., 274., 660., 1.), 0., TRACK);
        for (i, sample) in data.history.iter().enumerate() {
            if let Some(value) = sample {
                let height = (*value as f32 * 1.6).max(6.);
                p.rect_filled(
                    rect(30. + i as f32 * 11.08, 354. - height, 6., height),
                    3.,
                    CPU,
                );
            }
        }
        label(p, 30., 379., LEFT, t(Key::MinuteAgo), 23., MUTED);
        label(p, 690., 379., RIGHT, t(Key::TempRhNow), 23., MUTED);
        for (index, capacity) in data.capacities().into_iter().enumerate() {
            let y = 444. + index as f32 * 98.;
            let (key, color) = if index == 1 {
                (Key::DataFree, DISK)
            } else if capacity.is_some_and(|c| !c.available) {
                (Key::RamFree, RAM)
            } else {
                (Key::RamAvailable, RAM)
            };
            let left = if let Some(c) = capacity {
                let suffix = t(Key::MibTotal).replace("{n}", &(c.total / 1024).to_string());
                let x = label(p, 690., y, RIGHT, &suffix, 29., MUTED).left();
                let free = if c.free > 0 && c.free < 1024 {
                    "<1".into()
                } else {
                    (c.free / 1024).to_string()
                };
                label(p, x - 8., y, RIGHT, &free, 29., WHITE).left()
            } else {
                label(p, 690., y, RIGHT, "—", 29., MUTED).left()
            };
            fit_label(p, 30., y, LEFT, t(key), WHITE, left - 50.);
            p.rect_filled(rect(30., y + 30., 660., 8.), 4., TRACK);
            if let Some(c) = capacity.filter(|c| c.free > 0) {
                let width = 660. * c.free as f32 / c.total as f32;
                p.rect_filled(rect(30., y + 30., width.max(1.), 8.), 4., color);
            }
        }
        self.option(p, settings::top(5), t(Key::Processes), "", None);
    }

    pub(super) fn processes(&self, app: &App, p: &Painter) {
        let data = &app.about.resources;
        let t = |key| app.screen.prefs.locale.text(key);
        let cpu = format!("{} · {}", t(Key::Cpu), data.cpu());
        label(p, 690., 60., RIGHT, &cpu, 26., MUTED);
        let scroll = app.visual_scroll();
        let top = table_top(scroll);
        if top > settings::TOP {
            let p = &p.with_clip_rect(rect(30., settings::TOP, 660., top - settings::TOP));
            for (i, n) in data.cores.iter().enumerate() {
                let x = 30. + (i % 2) as f32 * 352.;
                let y = 156. - scroll + (i / 2) as f32 * 69.;
                label(p, x, y, LEFT, &format!("CPU {}", i + 1), 28., WHITE);
                let text = n.map_or_else(|| "—".into(), |v| format!("{v}%"));
                label(p, x + 308., y, RIGHT, &text, 27., WHITE);
                for k in 0..10 {
                    let x = x + 89. + k as f32 * 14.;
                    p.rect_filled(rect(x, y - 8., 11., 16.), 1., TRACK);
                    let fraction = (n.unwrap_or_default() as f32 / 10. - k as f32).clamp(0., 1.);
                    if fraction > 0. {
                        p.rect_filled(rect(x, y - 8., 11. * fraction, 16.), 1., CPU);
                    }
                }
            }
        }
        let y = top + ROW / 2.;
        label(p, 30., y, LEFT, t(Key::ProcessName), 26., MUTED);
        let cpu = format!("{}, %", t(Key::Cpu));
        for (col, x, text) in [
            (Sort::Cpu, 492., cpu.as_str()),
            (Sort::Memory, 690., t(Key::RamMib)),
        ] {
            let active = data.sort == col;
            let color = if active { WHITE } else { MUTED };
            let bounds = p.text(pos2(x, y), RIGHT, text, fit_font(p, text, 26., 145.), color);
            if active {
                let x = bounds.left() - 18.;
                let stroke = Stroke::new(2_f32, WHITE);
                for start in [pos2(x, y - 9.), pos2(x - 7., y + 2.), pos2(x + 7., y + 2.)] {
                    p.line_segment([start, pos2(x, y + 9.)], stroke);
                }
            }
        }
        let edge = top + ROW;
        p.rect_filled(rect(30., edge - 1., 660., 1.), 0., TRACK);
        let body = p.with_clip_rect(rect(30., edge, 660., (720. - edge).max(0.)));
        let center = (edge + 720.) / 2.;
        if data.loading_processes() {
            self.spinner(app, &body, pos2(360., center), "loading", 64., 1200);
            return;
        }
        if data.processes.is_empty() {
            label(
                &body,
                360.,
                center,
                Align2::CENTER_CENTER,
                t(Key::NoData),
                28.,
                MUTED,
            );
        }
        for (i, task) in data.processes.iter().enumerate() {
            let y = TABLE_TOP + ROW * (i as f32 + 1.5) - scroll;
            if y + ROW / 2. <= edge {
                continue;
            }
            if y - ROW / 2. >= 720. {
                break;
            }
            body.text(
                pos2(30., y),
                LEFT,
                &task.name,
                fit_font(&body, &task.name, 30., 320.),
                WHITE,
            );
            let cpu = task.cpu.map_or_else(|| "—".into(), |v| format!("{v:.1}"));
            label(
                &body,
                492.,
                y,
                RIGHT,
                &cpu,
                30.,
                if task.cpu.is_some() { CPU } else { MUTED },
            );
            label(
                &body,
                690.,
                y,
                RIGHT,
                &format!("{:.1}", task.mib),
                30.,
                WHITE,
            );
            body.rect_filled(rect(30., y + ROW / 2. - 1., 660., 1.), 0., TRACK);
        }
        self.scroll_indicator(app, p, 700.);
    }
}
