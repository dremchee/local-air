//! Live GPU contract. The page state lives in App, even across a driver failure.
use super::*;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub struct Turn {
    pub start: Duration,
    pub progress: f32,
    pub back: bool,
    pub rise: Option<bool>,
    pub effect: screen::Effect,
    pub fixed_top: usize,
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

    /// Free the textures of the shaders that are not among `keys`.
    fn keep_effects(&mut self, _keys: &[u64]) {}

    /// Compute a shader into the texture `TextureId::User(effect.key)`.
    fn effect(&mut self, effect: &ShaderJob<'_>) -> Result<()> {
        let _ = effect;
        Err("this display runs no shaders".into())
    }
}

/// One rectangle of a shader of an add-on.
pub struct ShaderJob<'a> {
    pub key: u64,
    /// The body of a fragment shader, see [`SHADER_HEADER`].
    pub source: &'a str,
    /// Width and height to compute it at.
    pub size: [u32; 2],
    pub values: [f32; 4],
}

/// What comes before the text of a shader in OpenGL ES 2.0.
pub const SHADER_HEADER: &str =
    "precision mediump float;\nuniform vec4 values;\nvarying mediump vec2 at;\n";

/// Computes shaders where the panel draws on the CPU, as in the simulator.
pub trait Shaders {
    /// The pixels row by row from the top.
    fn render(&mut self, effect: &ShaderJob<'_>) -> Result<egui::ColorImage>;
}

impl Egui {
    /// Let a panel that draws on the CPU compute shaders.
    pub fn with_shaders(mut self, shaders: impl Shaders + 'static) -> Self {
        self.shaders = Some(Box::new(shaders));
        self
    }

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
                fixed_top: app.navigation.motion.fixed_top,
            });
        // Textures of a pass that was drawn on the CPU come first.
        let mut missed = std::mem::take(&mut self.missed_textures);
        let delta = if missed.is_empty() {
            delta
        } else {
            missed.append(delta.clone());
            &missed
        };
        self.gpu.as_mut().expect("active GPU").present(Frame {
            background,
            turn,
            jobs,
            delta,
            scale,
        })
    }

    /// Keep the textures of a pass that the CPU draws for the next frame of
    /// the driver. egui hands each of them out only once.
    pub(super) fn keep_textures(&mut self, delta: egui::TexturesDelta) {
        if self.gpu_active() {
            self.missed_textures.append(delta);
        }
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
    held: Option<Instant>,
}

/// Time for a late page flip and for the web panel to report the failure.
const HOLD: Duration = Duration::from_secs(10);
/// The supervisor returns to the stock app after two panel failures within 120
/// seconds. An earlier one was before this process started.
const RESTART_BUDGET: Duration = Duration::from_secs(130);

impl Lcd {
    pub fn held(&self) -> bool {
        self.held.is_some()
    }

    /// Only a new process can open the driver again. `running` is the age of
    /// this one.
    pub fn needs_restart(&self, now: Instant, running: Duration) -> bool {
        running >= RESTART_BUDGET
            && self
                .held
                .is_some_and(|since| now.saturating_duration_since(since) >= HOLD)
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// A late page flip can change the active framebuffer after a timeout.
    /// Once held, do not probe the broken output or report it as verified.
    pub fn framebuffer(&mut self, verify: impl FnOnce() -> Result<u32>) -> Result<u32> {
        if self.held() {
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
        self.held = Some(Instant::now());
    }

    pub fn draw(&mut self, app: &mut App, ui: &mut Egui, scratch: &mut [Pixel]) -> Result<bool> {
        if self.held() {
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

/// The first pass creates the font texture, whoever draws it.
#[test]
fn textures_of_a_pass_on_the_cpu_reach_the_driver() {
    use egui::epaint::Primitive;
    #[derive(Default)]
    struct Strict(std::collections::HashSet<egui::TextureId>);
    impl Backend for Strict {
        fn present(&mut self, frame: Frame<'_>) -> Result<()> {
            for (id, update) in &frame.delta.set {
                assert!(update.pos.is_none() || self.0.contains(id));
                self.0.insert(*id);
            }
            for job in &frame.jobs {
                if let Primitive::Mesh(mesh) = &job.primitive {
                    let known = mesh.indices.is_empty() || self.0.contains(&mesh.texture_id);
                    assert!(known, "missing mesh texture");
                }
            }
            for id in &frame.delta.free {
                self.0.remove(id);
            }
            Ok(())
        }
    }

    let mut ui = Preview::new().unwrap().with_gpu(Strict::default());
    ui.egui
        .raster_strip(&mut [PANEL_BACKGROUND; SIDE], |_, _| {});
    let mut scratch = vec![[0; 4]; SIDE * SIDE];
    for page in [Page::Sensors, Page::History, Page::Legend, Page::Menu] {
        ui.app.navigation.page = page;
        ui.render(&mut scratch).unwrap();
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
    let now = Instant::now();
    assert!(!lcd.needs_restart(now, RESTART_BUDGET));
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
    // A failure soon after the start waits for the supervisor's budget.
    let later = Instant::now() + HOLD;
    assert!(lcd.needs_restart(later, RESTART_BUDGET));
    assert!(!lcd.needs_restart(later, RESTART_BUDGET - HOLD));
    assert!(!Lcd::default().needs_restart(later, RESTART_BUDGET));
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
