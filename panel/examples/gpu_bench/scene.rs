use super::{egl::Target, renderer::Benchmark};
use air_display::{history::Window, nav::Page, Preview, Result};
use serde_json::json;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mode {
    Cpu,
    Readback,
    Gbm,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Scene {
    Screen,
    Light,
    Swipe,
    History(Window),
}
impl Scene {
    fn solid(self) -> bool {
        matches!(self, Self::Screen | Self::Light)
    }
    pub(super) fn setup(
        self,
        mode: Mode,
        capture: Rc<Cell<bool>>,
        target: Option<Target>,
    ) -> Result<Preview> {
        let mut ui = Preview::new()?;
        if mode != Mode::Cpu {
            ui.egui = ui.egui.with_bench_renderer(Benchmark::new(
                (mode == Mode::Gbm).then_some(capture),
                self.solid(),
                target,
            )?);
        }
        self.prepare(&mut ui)?;
        Ok(ui)
    }

    pub(super) fn prepare(self, ui: &mut Preview) -> Result<()> {
        ui.app.navigation.motion.cancel();
        ui.app.navigation.scroll = 0.;
        let now = 30_i64 * 86_400_000;
        ui.app
            .observe(&json!({"version":1,"simulated":true,"now_ms":now,"sensors":{}}))?;
        ui.app.screen.prefs.automatic = false;
        ui.app.navigation.page = match self {
            Self::Screen => Page::Screen,
            Self::Light => Page::Light,
            Self::Swipe => Page::Sensors,
            Self::History(window) => {
                let values: Vec<_> = (0..window.count())
                    .map(|i| match window {
                        Window::Day => json!(550 + i * 73 % 1750),
                        Window::Month => {
                            json!({"min": 420 + i * 23 % 400, "max": 900 + i * 73 % 1400})
                        }
                    })
                    .collect();
                ui.app.open_history(window);
                ui.app.set_history(
                    &json!({"simulated":true,"window":window.name(),"now_ms":now,
                    "end_ms":now,"step_ms":window.step(),"sensors":{"co2":values}}),
                )?;
                Page::History
            }
        };
        Ok(())
    }
    pub(super) fn step(self, ui: &mut Preview, i: usize) {
        let t = i as f32 / 40.;
        match self {
            Self::Screen => ui.app.screen.prefs.percent = i.is_multiple_of(2),
            Self::Light => ui.app.screen.prefs.manual = 20 + (980. * t) as u16,
            Self::Swipe => ui.app.navigation.motion.drag = Some(t),
            Self::History(_) => ui.app.navigation.scroll = 15. * i as f32,
        }
    }
}
