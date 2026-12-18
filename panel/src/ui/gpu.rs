//! Live GPU contract. egui owns the page state, even across a driver failure.
use super::*;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct Turn {
    pub start: Duration,
    pub progress: f32,
    pub back: bool,
    pub rise: Option<bool>,
    pub effect: screen::Effect,
}

pub struct Frame<'a> {
    pub background: Pixel,
    pub turn: Option<Turn>,
    pub jobs: Vec<egui::ClippedPrimitive>,
    pub delta: &'a egui::TexturesDelta,
    pub scale: f32,
}

pub trait Backend {
    fn present(&mut self, frame: Frame<'_>) -> Result<()>;
}

impl Egui {
    /// Install before the first egui frame so the driver sees the initial atlas.
    pub fn with_gpu(mut self, driver: impl Backend + 'static) -> Self {
        self.gpu = Some(Box::new(driver));
        self
    }

    pub fn disable_gpu(&mut self) {
        self.gpu = None;
        self.transition = Default::default();
        self.saver_motion = Default::default();
        self.nav.motion.cancel();
    }

    pub(super) fn present_gpu(
        &mut self,
        pixels: &mut [Pixel],
        jobs: Vec<egui::ClippedPrimitive>,
        delta: &egui::TexturesDelta,
        scale: f32,
    ) -> Result<()> {
        // Mirror only atlas changes. An empty draw list skips software rasterization.
        if !delta.is_empty() {
            self.engine.render(
                &mut BufferMutRef::new(pixels, SIDE, SIDE),
                &[],
                delta,
                scale,
            );
        }
        let background = match self.nav.screen.mode {
            screen::Mode::Off => [0, 0, 0, 255],
            screen::Mode::Saver if self.nav.screen.prefs.saver == 0 => [14, 14, 14, 255],
            screen::Mode::Saver => [26, 26, 26, 255],
            _ => layers::PANEL_BACKGROUND,
        };
        let turn = self
            .nav
            .motion
            .transition()
            .map(|(progress, start, back)| Turn {
                progress,
                start,
                back,
                rise: self.nav.motion.transition_rise(),
                effect: self.nav.screen.prefs.effect,
            });
        self.gpu.as_mut().expect("active GPU").present(Frame {
            background,
            turn,
            jobs,
            delta,
            scale,
        })
    }
}

#[cfg(test)]
use std::{cell::RefCell, rc::Rc};

/// Rasterize the exact mesh stream destined for GLES on hosts without Mali.
#[cfg(test)]
pub(super) fn capture() -> (Egui, Rc<RefCell<Vec<Pixel>>>) {
    struct Capture {
        engine: EguiSoftwareRender,
        pixels: Rc<RefCell<Vec<Pixel>>>,
    }

    impl Backend for Capture {
        fn present(&mut self, frame: Frame<'_>) -> Result<()> {
            let mut pixels = self.pixels.borrow_mut();
            pixels.fill(frame.background);
            self.engine.render(
                &mut BufferMutRef::new(&mut pixels, SIDE, SIDE),
                &frame.jobs,
                frame.delta,
                frame.scale,
            );
            Ok(())
        }
    }

    let pixels = Rc::new(RefCell::new(vec![[0; 4]; SIDE * SIDE]));
    let ui = Egui::new().unwrap().with_gpu(Capture {
        pixels: pixels.clone(),
        engine: EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false),
    });
    (ui, pixels)
}

#[test]
fn presentation_failure_repaints_selected_page_with_the_mirrored_atlas() {
    struct Fault(usize);
    impl Backend for Fault {
        fn present(&mut self, _: Frame<'_>) -> Result<()> {
            if self.0 == 0 {
                return Err("simulated failed flip".into());
            }
            self.0 -= 1;
            Ok(())
        }
    }

    for good_frames in [0, 1] {
        let mut ui = Egui::new().unwrap().with_gpu(Fault(good_frames));
        let mut reference = Egui::new().unwrap();
        let mut shown = vec![[0; 4]; SIDE * SIDE];
        let mut expected = shown.clone();
        if good_frames > 0 {
            ui.render(&mut shown).unwrap();
            assert!(ui.gpu_active());
            reference.render(&mut expected).unwrap();
            ui.nav.motion.page(ui.nav.page, Page::Menu, false);
        }
        for page in [Page::Menu, Page::Screen] {
            ui.nav.page = page;
            reference.nav.page = page;
            ui.render(&mut shown).unwrap();
            reference.render(&mut expected).unwrap();
            assert!(!ui.gpu_active());
            assert!(ui.nav.motion.transition().is_none());
            assert_eq!(ui.nav.page, page);
            let mismatch = shown
                .iter()
                .zip(&expected)
                .filter(|(p, q)| (0..3).any(|i| p[i].abs_diff(q[i]) > 4))
                .count();
            assert!(mismatch < 100, "{page:?} mismatches={mismatch}");
        }
    }
}
