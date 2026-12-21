//! Live GPU contract. The page state lives in App, even across a driver failure.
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

    pub(super) fn present_gpu(
        &mut self,
        app: &App,
        jobs: Vec<egui::ClippedPrimitive>,
        delta: &egui::TexturesDelta,
        scale: f32,
    ) -> Result<()> {
        let background = match app.screen.mode {
            screen::Mode::Off => [0, 0, 0, 255],
            screen::Mode::Saver if app.screen.prefs.eyes => [0, 0, 0, 255],
            screen::Mode::Saver if app.screen.prefs.saver == 0 => [14, 14, 14, 255],
            screen::Mode::Saver => [26, 26, 26, 255],
            _ => layers::PANEL_BACKGROUND,
        };
        let turn = app
            .navigation
            .motion
            .transition()
            .map(|(progress, start, back)| Turn {
                progress,
                start,
                back,
                rise: app.navigation.motion.transition_rise(),
                effect: app.screen.prefs.effect,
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
pub(super) fn capture() -> (Preview, Rc<RefCell<Vec<Pixel>>>) {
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
    let ui = Preview::new().unwrap().with_gpu(Capture {
        pixels: pixels.clone(),
        engine: EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false),
    });
    (ui, pixels)
}

/// Keep the driver and its front buffer alive on a failed presentation.
/// A failed first frame cannot confirm a new install or a trial.
#[derive(Default)]
pub struct Lcd {
    frames: u64,
    held: bool,
}

impl Lcd {
    pub fn held(&self) -> bool {
        self.held
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// A late page flip can change the active framebuffer after a timeout.
    /// Once held, do not probe the broken output or report it as verified.
    pub fn framebuffer(&mut self, verify: impl FnOnce() -> Result<u32>) -> Result<u32> {
        if self.held {
            return Ok(0);
        }
        match verify() {
            Err(error) if self.frames > 0 => {
                self.hold(error);
                Ok(0)
            }
            result => result,
        }
    }

    fn hold(&mut self, error: Box<dyn std::error::Error>) {
        air_journal::report!(
            "Mali presentation stopped after frame {}: {error}",
            self.frames
        );
        self.held = true;
    }

    pub fn draw(&mut self, app: &mut App, ui: &mut Egui, scratch: &mut [Pixel]) -> Result<bool> {
        if self.held {
            return Ok(false);
        }
        if !ui.gpu_active() {
            return Err("LCD requires Mali".into());
        }
        match ui.render(app, scratch) {
            Ok(()) => {
                self.frames += 1;
                Ok(true)
            }
            Err(error) if self.frames > 0 => {
                self.hold(error);
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }
}

#[test]
fn lcd_never_repaints_or_retries_after_a_failed_flip() {
    struct Fault(usize);
    impl Backend for Fault {
        fn present(&mut self, _: Frame<'_>) -> Result<()> {
            let frame = self.0;
            self.0 += 1;
            match frame {
                0 => Ok(()),
                1 => Err("simulated failed flip".into()),
                _ => panic!("unexpected retry"),
            }
        }
    }

    let mut scratch = vec![[42; 4]; SIDE * SIDE];
    let mut lcd = Lcd::default();
    let mut ui = Preview::new().unwrap();
    assert!(lcd.draw(&mut ui.app, &mut ui.egui, &mut scratch).is_err());
    let mut ui = ui.with_gpu(Fault(1));
    assert!(lcd.draw(&mut ui.app, &mut ui.egui, &mut scratch).is_err());
    assert_eq!(lcd.frames(), 0);
    let mut ui = Preview::new().unwrap().with_gpu(Fault(0));
    assert!(lcd.draw(&mut ui.app, &mut ui.egui, &mut scratch).unwrap());
    for _ in 0..3 {
        assert!(!lcd.draw(&mut ui.app, &mut ui.egui, &mut scratch).unwrap());
        assert_eq!(lcd.frames(), 1);
        assert!(lcd.held() && ui.egui.gpu_active());
        assert_eq!(
            lcd.framebuffer(|| panic!("unexpected DRM query")).unwrap(),
            0
        );
        assert!(scratch.iter().all(|pixel| *pixel == [42; 4]));
    }
}

#[test]
fn lost_scanout_holds_the_display_only_after_startup() {
    let mut lcd = Lcd::default();
    assert!(lcd.framebuffer(|| Err("no LCD".into())).is_err());
    let (mut ui, _) = capture();
    let mut scratch = vec![[0; 4]; SIDE * SIDE];
    assert!(lcd.draw(&mut ui.app, &mut ui.egui, &mut scratch).unwrap());
    assert_eq!(lcd.framebuffer(|| Ok(7)).unwrap(), 7);
    assert_eq!(lcd.framebuffer(|| Err("lost LCD".into())).unwrap(), 0);
    assert!(!lcd.draw(&mut ui.app, &mut ui.egui, &mut scratch).unwrap());
    assert_eq!(lcd.frames(), 1);
}
