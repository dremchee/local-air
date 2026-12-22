//! Rendering and touch screens. Shared controls are in widgets.
mod addon;
mod boot;
mod cards;
mod dialog;
mod effect;
mod forecast;
pub mod gpu;
mod gpu_home;
pub mod history;
mod icons;
mod installation;
mod layers;
mod menu;
mod mqtt;
mod preview;
pub mod quality;
mod resources;
mod savers;
mod scroll;
pub(crate) mod segments;
pub mod settings;
mod strip;
mod transition;
mod tvoc;
mod typography;
mod web;
mod widgets;
mod wifi;

use super::*;
use crate::app::grid::CARDS;
use crate::{app::App, nav::Page};
use crate::{locale::Key, wifi_driver::Link};
use dialog::Dialog;
use egui::{
    pos2, vec2, Align2, Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Painter,
    Pos2, RawInput, Rect, TextureHandle,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
#[cfg(test)]
use serde_json::Value;
use std::io;
use std::sync::OnceLock;

pub use boot::{render_boot, BootLogo, BOOT_DURATION};
pub use preview::Preview;

// Shared by the software renderer, the GPU and cached page transitions.
pub use air_ui::color::BACKGROUND;
pub const PANEL_BACKGROUND: Pixel = [BACKGROUND.b(), BACKGROUND.g(), BACKGROUND.r(), 255];
pub(crate) use air_ui::color::{self, ACCENT};
pub(crate) use air_ui::text;

/// Only the GPU benchmarks substitute the rasterizer. The production
/// panel retains static dispatch and has no dependency on the Mali driver.
#[cfg(feature = "gpu-bench")]
pub trait BenchRenderer {
    fn check(&mut self) -> Result<()> {
        Ok(())
    }

    /// Compose the entire history page with egui primitives on the GPU.
    fn begin_history(&mut self, _background: Pixel) {}

    fn gpu_history(&self) -> bool {
        false
    }

    /// Return true when the two-page texture will be composited by the GPU.
    fn slide(&mut self, _offset: usize) -> bool {
        false
    }

    fn render(
        &mut self,
        buffer: &mut BufferMutRef<'_>,
        jobs: &[egui::ClippedPrimitive],
        delta: &egui::TexturesDelta,
        scale: f32,
    );
}

#[cfg(feature = "gpu-bench")]
impl BenchRenderer for EguiSoftwareRender {
    fn render(
        &mut self,
        buffer: &mut BufferMutRef<'_>,
        jobs: &[egui::ClippedPrimitive],
        delta: &egui::TexturesDelta,
        scale: f32,
    ) {
        EguiSoftwareRender::render(self, buffer, jobs, delta, scale);
    }
}

pub struct Egui {
    ctx: Context,
    /// The name on the add-on tile of the cached menu.
    addon_tile: Option<String>,
    addon_images: std::collections::HashMap<u64, TextureHandle>,
    addon_effects: std::collections::HashMap<u64, addon::Computed>,
    shaders: Option<Box<dyn gpu::Shaders>>,
    gpu: Option<Box<dyn gpu::Backend>>,
    /// Textures the CPU drew with that the GPU driver has yet to receive.
    missed_textures: egui::TexturesDelta,
    #[cfg(not(feature = "gpu-bench"))]
    engine: EguiSoftwareRender,
    #[cfg(feature = "gpu-bench")]
    engine: Box<dyn BenchRenderer>,
    layer: Option<layers::Layer>,
    /// Pixels of the last discarded layer. A card rebuild follows every shown
    /// sample, and reusing this keeps a 4 MB mmap, page faults and memset off
    /// each one.
    spare: Vec<[u8; 4]>,
    /// The layer shown before the current one, kept for the way back.
    previous_layer: Option<layers::Layer>,
    segment_strips: Option<segments::Strips>,
    scroll_cache: Option<scroll::Cache>,
    forecast_strip: Option<strip::Strip<forecast::view::ChartKey>>,
    forecast_chrome: Option<(forecast::view::ChromeKey, Vec<Pixel>)>,
    digits: Vec<layers::Bitmap>,
    hands: [savers::Hand; 3],
    axis: layers::Bitmap,
    /// The fonts cover Chinese city names and keyboard text.
    cjk: bool,
    text: air_ui::text::Measure,
    /// `App::home_revision` of the cached home surfaces.
    home_revision: u64,
    saver_motion: savers::SaverMotion,
    transition: transition::Frame,
    icons: icons::Icons,
}

fn rgba(bytes: &[u8]) -> Result<([usize; 2], Vec<u8>)> {
    let mut decoder = png::Decoder::new(io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info()?;
    let mut data = vec![0; reader.output_buffer_size().ok_or("png too large")?];
    let info = reader.next_frame(&mut data)?;
    assert_eq!(info.color_type, png::ColorType::Rgba);
    Ok(([info.width as usize, info.height as usize], data))
}

/// D-DIN Condensed by Datto, SIL OFL 1.1 (`assets/fonts/D-DIN-OFL.txt`).
/// It is embedded, so the panel needs no stock font for its digits.
const DIGITS: &[u8] = include_bytes!("../../assets/fonts/D-DINCondensed.ttf");

/// The widths of the characters an add-on is likely to write, so that it can
/// measure its text without the fonts.
pub(crate) fn metrics() -> Result<air_addon::wire::Metrics> {
    static METRICS: OnceLock<air_addon::wire::Metrics> = OnceLock::new();
    if let Some(metrics) = METRICS.get() {
        return Ok(metrics.clone());
    }
    // A context of its own: the widths do not depend on what is on screen.
    let ctx = egui::Context::default();
    let mut definitions = egui::FontDefinitions::empty();
    let [body, digits] = font_files()?;
    for (name, family, file) in [
        ("body", FontFamily::Proportional, body),
        ("din", din(), digits),
    ] {
        let font = FontData::from_owned(file.into_owned());
        definitions.font_data.insert(name.into(), font.into());
        definitions.families.insert(family, vec![name.into()]);
    }
    ctx.set_fonts(definitions);
    // The fonts are there after the first frame.
    let _ = ctx.run_ui(Default::default(), |_| {});
    // Large, so that rounding to pixels does not show.
    const SIZE: f32 = 100.;
    let widths = |family: FontFamily, chars: &mut dyn Iterator<Item = char>| {
        let font = FontId::new(SIZE, family);
        ctx.fonts_mut(|fonts| {
            chars
                .map(|c| (c, fonts.glyph_width(&font, c) / SIZE))
                .collect()
        })
    };
    let printable = (' '..='~').chain('\u{a0}'..='ÿ').chain('Ѐ'..='џ');
    let mut body = printable.chain("„–—‘’“”…№₂‹›".chars());
    let mut digits = "0123456789:.,-+% °/".chars();
    let metrics = air_addon::wire::Metrics {
        body: widths(FontFamily::Proportional, &mut body),
        digits: widths(din(), &mut digits),
    };
    Ok(METRICS.get_or_init(|| metrics).clone())
}

/// The files of the fonts of the text and of the digits.
fn font_files() -> Result<[std::borrow::Cow<'static, [u8]>; 2]> {
    use std::borrow::Cow;
    // The monitor has Roboto of its own.
    #[cfg(feature = "device-assets")]
    let body = Cow::Owned(std::fs::read("/usr/lib/fonts/Roboto-Regular.ttf")?);
    #[cfg(not(feature = "device-assets"))]
    let body = Cow::Borrowed(&include_bytes!("../../assets/fonts/Roboto-Regular.ttf")[..]);
    Ok([body, Cow::Borrowed(DIGITS)])
}

fn din() -> FontFamily {
    air_ui::text::digits()
}

impl Egui {
    pub fn new() -> Result<Self> {
        #[cfg(feature = "device-assets")]
        let assets = device_assets::icons(std::path::Path::new("/data/bin/SnowApp"))?;
        let fonts = font_files()?.map(|file| match file {
            std::borrow::Cow::Borrowed(file) => FontData::from_static(file),
            std::borrow::Cow::Owned(file) => FontData::from_owned(file),
        });
        #[cfg(feature = "device-assets")]
        return Self::with_resources(fonts, assets);
        #[cfg(not(feature = "device-assets"))]
        Self::with_resources(fonts)
    }

    /// The initial state, with the keyboards these fonts can draw and the
    /// height of texts in them.
    pub fn new_app(&self) -> App {
        let mut app = App::co2();
        app.editors.cjk = self.cjk;
        app.text = self.text.clone();
        app
    }

    fn image(&self, p: &Painter, key: &str, x: f32, y: f32) {
        self.icon(key).paint(p, pos2(x, y));
    }

    /// A loaded icon with the tint it is always drawn with.
    fn icon(&self, key: &str) -> air_ui::icon::Icon {
        let icon = &self.icons[key];
        air_ui::icon::Icon {
            texture: icon.id(),
            size: icon.size_vec2(),
            tint: match key {
                "checked" => ACCENT,
                "key_upper" => BACKGROUND,
                _ => Color32::WHITE,
            },
        }
    }

    /// The back chevron. On keyboard pages it points down, where the
    /// keyboard goes when the page closes.
    fn back(&self, p: &Painter, y: f32, down: bool) {
        if !down {
            return self.image(p, "back", 30., y);
        }
        let mut mesh = egui::Mesh::with_texture(self.icons["back"].id());
        mesh.add_rect_with_uv(
            Rect::from_min_size(pos2(30., y), vec2(60., 60.)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        mesh.rotate(
            egui::emath::Rot2::from_angle(-std::f32::consts::FRAC_PI_2),
            pos2(60., y + 30.),
        );
        p.add(mesh);
    }

    /// Warm the glyph atlas in the same BGRA buffer. Do not present these frames.
    /// Return to the real selection even if rendering fails.
    pub fn prepare_cards(&mut self, app: &mut App, pixels: &mut [Pixel]) -> Result<()> {
        // A live renderer presents immediately, including during warmup.
        if self.gpu_active() {
            return Ok(());
        }
        let selected = app.navigation.selected;
        for index in 1..KEYS.len() {
            app.navigation.selected = (selected + index) % KEYS.len();
            let frame = self.render(app, pixels);
            app.navigation.selected = selected;
            frame?;
        }
        self.render(app, pixels)
    }

    #[cfg(feature = "gpu-bench")]
    pub fn with_bench_renderer(mut self, engine: impl BenchRenderer + 'static) -> Self {
        self.engine = Box::new(engine);
        self
    }

    fn gpu_history(&self) -> bool {
        #[cfg(feature = "gpu-bench")]
        if self.engine.gpu_history() {
            return true;
        }
        self.gpu_active()
    }

    pub fn gpu_active(&self) -> bool {
        self.gpu.is_some()
    }

    /// Draws one frame of `app`. Cached cards follow its revision counter, so
    /// one renderer must keep drawing the same `App`.
    pub fn render(&mut self, app: &mut App, pixels: &mut [Pixel]) -> Result<()> {
        if pixels.len() != SIDE * SIDE {
            return Err("invalid BGRA buffer".into());
        }
        app.refresh_readings();
        self.addon_images(app);
        self.addon_tile(app);
        self.addon_shaders(app);
        if self.home_revision != app.home_revision {
            self.home_revision = app.home_revision;
            self.invalidate_cards();
        }
        let mode = app.screen.mode;
        let (visible, level) = app.screen.visible_frame(app.navigation.motion.now);
        // Keep input, deadlines and the backlight on the logical mode even
        // when drawing the outgoing page or recovering from a failed flip.
        app.screen.mode = visible;
        let result = self.render_frame(app, pixels, level);
        app.screen.mode = mode;
        result
    }

    fn render_frame(&mut self, app: &mut App, pixels: &mut [Pixel], level: f32) -> Result<()> {
        self.update_saver_motion(app);
        let eyes = app.screen.mode == screen::Mode::Saver && app.screen.prefs.eyes;
        let shade = if eyes {
            0
        } else {
            ((1. - level) * 255.).round() as u8
        };
        let began = std::time::Instant::now();
        if !self.gpu_active() {
            self.capture_transition(app, pixels);
            if self.reuse_transition(app, pixels) {
                self.paint_offer(app, pixels);
                return Ok(());
            }
            self.background(app, pixels);
        }
        if self.gpu_active() {
            self.update_gpu_saver(app);
        }
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(SIDE as f32, SIDE as f32));
        let out = self.ctx.run_ui(
            RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let p = ui.painter();
                if self.gpu_active() && shade > 0 {
                    self.ctx
                        .layer_painter(egui::LayerId::new(
                            egui::Order::Debug,
                            egui::Id::new("saver fade"),
                        ))
                        .rect_filled(rect, 0., Color32::from_black_alpha(shade));
                }
                if app.screen.mode == screen::Mode::Off {
                    return;
                }

                if app.screen.mode == screen::Mode::Saver {
                    if !eyes && app.addon_saver_active() {
                        self.addon_drawing(app, p, rect);
                        return;
                    }
                    if eyes {
                        self.paint_eyes(p, level);
                        return;
                    }
                    if self.gpu_active() {
                        self.gpu_saver(app, p, app.screen.prefs.saver);
                        return;
                    }
                    self.saver(app, p, app.screen.prefs.saver);
                    return;
                }
                if self.gpu_active() && app.installation_visible() {
                    self.installation_entry(
                        app,
                        &self.ctx.layer_painter(egui::LayerId::new(
                            egui::Order::Tooltip,
                            egui::Id::new("installation"),
                        )),
                    );
                }
                if app.screen.save_error {
                    let fg = self.ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::new("save error"),
                    ));
                    fg.rect_filled(
                        Rect::from_min_size(pos2(146., 4.), vec2(428., 40.)),
                        8.,
                        color::ERROR_BANNER,
                    );
                    fg.text(
                        pos2(360., 24.),
                        Align2::CENTER_CENTER,
                        app.screen.prefs.locale.text(Key::SaveError),
                        FontId::proportional(24.),
                        Color32::WHITE,
                    );
                }
                if self.power_page(app, p)
                    || self.installation_page(app, p)
                    || self.forecast_page(app, p)
                    || self.tvoc_page(app, p)
                    || self.offset_page(app, p)
                    || self.units_page(app, p)
                    || self.wifi_page(app, p)
                    || self.language_page(app, p)
                    || self.about_page(app, p)
                    || self.update_page(app, p)
                    || self.location_page(app, p)
                    || self.weather_page(app, p)
                    || self.web_page(app, p)
                    || self.mqtt_page(app, p)
                    || self.reset_page(app, p)
                    || self.datetime_page(app, p)
                    || self.display_page(app, p)
                    || self.addon_page(app, p)
                {
                    return;
                }
                if matches!(app.navigation.page, Page::History | Page::Legend) {
                    self.history_page(app, p);
                    return;
                }
                if app.navigation.page == Page::Menu {
                    self.menu(app, p);
                    return;
                }
                // The cached home pages have no room for a fourth one, so
                // the add-on takes the path that draws every page.
                if self.gpu_active() || app.first_home() < -1 {
                    self.gpu_home(app, p);
                    return;
                }
                self.header(app, p);
                let pos = app
                    .navigation
                    .motion
                    .position(app.navigation.page.home_index());
                let x = (-720. * pos).round();
                let cached = self.use_cards(app);
                if cached {
                    self.cached_preparing_icons(app, p, x);
                } else if pos < 1. {
                    let centers = self.sensors(
                        app,
                        &p.with_clip_rect(Rect::from_min_max(Pos2::ZERO, pos2(x + 720., 720.))),
                        x,
                    );
                    self.preparing_icons(app, p, &centers, 0.);
                }
                if !cached && pos > 0. {
                    if app.navigation.motion.sliding_light() {
                        self.quick_light(app, p, x + 720., true);
                    } else {
                        self.quick_buttons(app, p, x + 720.);
                    }
                }
                self.tvoc_warning(app, p);
            },
        );
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        if self.gpu_active() {
            return self.present_gpu(app, prims, &out.textures_delta, out.pixels_per_point);
        }
        self.engine.render(
            &mut BufferMutRef::new(pixels, SIDE, SIDE),
            &prims,
            &out.textures_delta,
            out.pixels_per_point,
        );
        #[cfg(feature = "gpu-bench")]
        self.engine.check()?;
        self.shade_forecast(app, pixels);
        self.shade_history(app, pixels);
        self.compose_transition(app, pixels, began);
        self.compose_saver_motion(app, pixels);
        self.paint_offer(app, pixels);
        if shade > 0 {
            let k = (256. * level).round() as u32;
            for pixel in pixels {
                *pixel = effect::dim(*pixel, k);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
