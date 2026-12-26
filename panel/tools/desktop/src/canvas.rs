//! A piece of the window drawn with egui in the scale of the display. The
//! window shell and the side panel each have one.
use crate::kit::theme::BACKGROUND;
use air_display::Pixel;
use egui::{
    vec2, CentralPanel, Color32, Context, Event, FontData, FontDefinitions, FontFamily, Frame,
    Pos2, RawInput, Rect, Ui, ViewportId, Visuals,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use std::time::{Duration, Instant};

const FONT: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Regular.ttf");

pub struct Canvas {
    ctx: Context,
    engine: EguiSoftwareRender,
    pub pixels: Vec<Pixel>,
    /// Retain the hit-test result while the window reuses these pixels.
    pub pointing: bool,
    events: Vec<Event>,
    background: Color32,
    start: Instant,
    /// When egui wants another frame.
    repaint: Option<Instant>,
}

impl Canvas {
    pub fn new() -> Self {
        let ctx = Context::default();
        // A tab puts its own controls where those of another one stood, which a
        // debug build of egui marks in red.
        #[cfg(debug_assertions)]
        ctx.all_styles_mut(|style| style.debug.warn_if_rect_changes_id = false);
        let mut fonts = FontDefinitions::empty();
        fonts
            .font_data
            .insert("roboto".into(), FontData::from_static(FONT).into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.insert(family, vec!["roboto".into()]);
        }
        ctx.set_fonts(fonts);
        ctx.set_visuals(Visuals::dark());
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        Self {
            ctx,
            engine: EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false),
            pixels: Vec::new(),
            pointing: false,
            events: Vec::new(),
            background: BACKGROUND,
            start: Instant::now(),
            repaint: Some(Instant::now()),
        }
    }

    /// One that is laid over the rest of the window.
    pub fn transparent() -> Self {
        Self {
            background: Color32::TRANSPARENT,
            ..Self::new()
        }
    }

    pub fn input(&mut self, event: Event) {
        self.events.push(event);
    }

    /// Draw again even without an event.
    pub fn refresh(&mut self) {
        self.repaint = Some(Instant::now());
    }

    /// Close an open list, for a press outside this piece of the window.
    pub fn close_popups(&mut self) {
        if egui::Popup::is_any_open(&self.ctx) {
            egui::Popup::close_all(&self.ctx);
            self.refresh();
        }
    }

    /// True when there is something new to draw.
    pub fn pending(&self, now: Instant) -> bool {
        !self.events.is_empty() || self.repaint.is_some_and(|at| now >= at)
    }

    /// Draw `contents` into `pixels`, `size` physical pixels large.
    pub fn draw(&mut self, size: [usize; 2], scale: f32, mut contents: impl FnMut(&mut Ui)) {
        let ground = self.background;
        self.pixels.clear();
        self.pixels.resize(
            size[0] * size[1],
            [ground.b(), ground.g(), ground.r(), ground.a()],
        );
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(size[0] as f32, size[1] as f32) / scale,
            )),
            time: Some(self.start.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        input
            .viewports
            .entry(ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(scale);
        let out = self.ctx.run_ui(input, |ui| {
            CentralPanel::default()
                .frame(Frame::new().fill(ground))
                .show_inside(ui, &mut contents);
        });
        self.pointing = out.platform_output.cursor_icon == egui::CursorIcon::PointingHand;
        self.repaint = out
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|v| v.repaint_delay)
            .filter(|delay| *delay < Duration::from_secs(60))
            .map(|delay| Instant::now() + delay);
        let jobs = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        self.engine.render(
            &mut BufferMutRef::new(&mut self.pixels, size[0], size[1]),
            &jobs,
            &out.textures_delta,
            out.pixels_per_point,
        );
    }
}
