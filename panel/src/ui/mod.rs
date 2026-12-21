//! Rendering and touch screens. Shared controls are in widgets.
mod boot;
mod cards;
mod dialog;
mod effect;
pub(crate) mod forecast;
pub mod gpu;
mod gpu_home;
pub mod history;
mod icons;
mod installation;
mod layers;
mod menu;
pub mod mqtt;
mod package;
mod package_screen;
pub mod quality;
mod resources;
mod savers;
mod scroll;
pub(crate) mod segments;
pub mod settings;
mod strip;
mod transition;
pub(crate) mod tvoc;
mod typography;
mod web;
mod widgets;
pub mod wifi;

use super::*;
use crate::{
    app::App,
    nav::{Page, CARDS},
};
use crate::{locale::Key, wifi_driver::Link};
use air_sensors::state::StationState;
use dialog::Dialog;
use egui::{
    pos2, vec2, Align2, Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Painter,
    Pos2, RawInput, Rect, TextureHandle,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use serde_json::Value;
use settings::offset::sensor_reset::{ResetSensor, SensorReset};
use std::io;

pub use boot::{render_boot, BootLogo, BOOT_DURATION};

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
    gpu: Option<Box<dyn gpu::Backend>>,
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
    pub app: App,
    pub battery: Option<u8>,
    pub supply: Option<system::Supply>,
    saver_motion: savers::SaverMotion,
    transition: transition::Frame,
    link: Link,
    wifi_icon: &'static str,

    series: [Option<history::Series>; 2],
    series_session: u64,
    pub history_loading: bool,
    simulated: bool,
    history_day_offset: bool,
    history_day_starts: bool,
    history_display: bool,
    sensor_resets: [Option<SensorReset>; 2],
    tvoc_startup: Option<tvoc::Startup>,
    now_ms: i64,
    icons: icons::Icons,
    /// Icons of the package quick buttons, off and on, in the order of
    /// `Registry::quick_buttons`.
    package_icons: Vec<[TextureHandle; 2]>,
    /// Icons of package screens.
    screen_icons: package_screen::ScreenIcons,
    values: [Measurement; 5],
    originals: [Option<f64>; 5],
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

fn din() -> FontFamily {
    air_ui::text::digits()
}

impl Egui {
    pub fn new() -> Result<Self> {
        #[cfg(feature = "device-assets")]
        let assets = device_assets::icons(std::path::Path::new("/data/bin/SnowApp"))?;
        #[cfg(feature = "device-assets")]
        let fonts = [
            FontData::from_owned(std::fs::read("/usr/lib/fonts/Roboto-Regular.ttf")?),
            FontData::from_static(DIGITS),
        ];
        #[cfg(not(feature = "device-assets"))]
        let fonts = [
            FontData::from_static(include_bytes!("../../assets/fonts/Roboto-Regular.ttf")),
            FontData::from_static(DIGITS),
        ];
        #[cfg(feature = "device-assets")]
        return Self::with_resources(fonts, assets);
        #[cfg(not(feature = "device-assets"))]
        Self::with_resources(fonts)
    }

    /// Compare the visible timers on all five cards. The collector already subtracts time
    /// since the last sample, including when the wall clock is unavailable.
    pub fn countdown_changed(&self, state: &Value) -> bool {
        StationState::decode(state).is_ok_and(|state| self.countdown_changed_state(&state))
    }

    pub fn countdown_changed_state(&self, state: &StationState) -> bool {
        if self.app.screen.mode != screen::Mode::Active || self.app.power != system::Power::Closed {
            return false;
        }
        if self.app.navigation.page == Page::Offset(offset::View::ResetTvoc) {
            return self.tvoc_startup != tvoc::Startup::from_state(state);
        }
        if self.app.navigation.page != Page::Sensors {
            return false;
        }
        let seconds = |ms: u64| ms.div_ceil(1000);
        crate::SENSORS.iter().enumerate().any(|(i, &sensor)| {
            self.values[i].remaining_ms.map(seconds)
                != Measurement::remaining(sensor.key(), state.sensors.get(sensor)).map(seconds)
        })
    }

    pub fn update(&mut self, s: &Value) -> Result<()> {
        #[cfg(feature = "reset-sim")]
        {
            self.app.sensors.reset_demo = None;
        }
        self.update_state(&StationState::decode(s)?);
        Ok(())
    }

    pub fn update_state(&mut self, s: &StationState) {
        // A regular snapshot never authorizes interactive simulation, even
        // when replaying a scripted reset with a confirmation on screen.
        #[cfg(feature = "reset-sim")]
        {
            self.app.sensors.reset_demo = None;
        }
        self.values = app::measurements::decode_state(s);
        self.app.editors.offset.co2 = s
            .co2_service
            .as_ref()
            .map(settings::offset::calibration::Service::from_report);
        self.app.about.observe(s);
        let had_summary = self.app.has_summary();
        self.app.forecast_update(s);
        self.app
            .update_time_sync(s.time_sync.as_deref(), s.time_sync_error.as_deref());
        self.sensor_resets = [None; 2];
        if s.reset_replay() {
            for sensor in ResetSensor::ALL {
                let i = sensor.measurement_index();
                let reset = match sensor {
                    ResetSensor::Co2 => &s.co2_reset,
                    ResetSensor::Tvoc => &s.tvoc_reset,
                }
                .as_ref()
                .map(|report| SensorReset::from_report(report, sensor));
                if reset.is_some_and(|reset| reset.initializing(&self.values[i])) {
                    self.values[i] = Measurement {
                        state: "initializing".into(),
                        remaining_ms: reset.and_then(SensorReset::remaining),
                        ..Default::default()
                    };
                }
                self.sensor_resets[sensor as usize] = reset;
            }
        }
        self.tvoc_startup = tvoc::Startup::from_state(s);
        self.app.editors.offset.tvoc = s.tvoc_reset_run;
        self.app.editors.offset.tvoc_warming = self.tvoc_startup.is_some();
        self.app.sensors.tvoc.observe(&self.values[1]);
        self.app.sync_tvoc_warning();
        self.app.sensors.indices = history::Indices::read(s, &self.values);
        self.invalidate_cards();
        self.originals = self.values.each_ref().map(|m| m.value);
        self.now_ms = s.now_ms;
        self.simulated = s.simulated();
        self.app.about.readings = app::measurements::Readings::new(s, &self.values);
        if self.app.sensors.tvoc.initializing {
            self.app.about.readings.states[1] = Some(Key::SensorResetRunning);
        }
        let display = !self.simulated && s.history_display;
        if display != self.history_display {
            self.clear_history();
            self.history_display = display;
        }
        self.history_day_offset = !self.simulated && s.history_day_offset;
        self.history_day_starts = !self.simulated && s.history_day_starts;
        if s.clock_available == Some(false) {
            self.app.sync_display_time(None);
            self.clear_history();
        } else {
            let screen = &mut self.app.screen;
            screen.clock_unavailable = false;
            // Demo packets carry elapsed sensor time plus a checked civil
            // clock. Keep now_ms relative for the indoor history cursor.
            let demo = self.app.forecast.demo_clock();
            screen.unix = demo.unwrap_or(self.now_ms / 1000) + screen.prefs.correction;
        }
        if had_summary {
            self.app.reconcile_summary();
        }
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

    /// The icon, TVOC warning and idle timers all use the last confirmed supply.
    pub fn update_supply(&mut self, status: &str) -> bool {
        let Some(supply) = system::Supply::parse(status) else {
            return false;
        };
        let changed = self.supply.replace(supply) != Some(supply);
        self.app.sensors.tvoc.battery = supply == system::Supply::Battery;
        self.app.sync_tvoc_warning() || (changed && self.app.screen.mode == screen::Mode::Active)
    }

    /// The header is live, but the quick menu shares the cached swipe surface.
    pub fn set_link(&mut self, link: Link, elapsed: std::time::Duration) -> bool {
        let icon = link.icon(elapsed);
        if self.link == link && self.wifi_icon == icon {
            return false;
        }
        if (self.link == Link::NoAddress) != (link == Link::NoAddress) {
            self.invalidate_cards();
        }
        self.link = link;
        self.wifi_icon = icon;
        true
    }

    /// Warm the glyph atlas in the same BGRA buffer. Do not present these frames.
    /// Return to the real selection even if rendering fails.
    pub fn prepare_cards(&mut self, pixels: &mut [Pixel]) -> Result<()> {
        // A live renderer presents immediately, including during warmup.
        if self.gpu_active() {
            return Ok(());
        }
        let selected = self.app.navigation.selected;
        for index in 1..KEYS.len() {
            self.app.navigation.selected = (selected + index) % KEYS.len();
            let frame = self.render(pixels);
            self.app.navigation.selected = selected;
            frame?;
        }
        self.render(pixels)
    }

    fn adjusted_value(&self, i: usize) -> Option<f64> {
        self.originals[i].map(|raw| self.app.about.readings.adjust(&self.app, i, raw))
    }

    // The local switch is immediate. Old snapshots may still be in flight
    // for several seconds, even after the worker has stopped the previous run.
    fn sync_pm25_card(&mut self) {
        let Some(state) = self
            .app
            .about
            .readings
            .pm25_override(&self.app, self.values[0].state == "disabled")
        else {
            return;
        };
        if self.values[0].state != state {
            self.values[0] = Measurement {
                state: state.into(),
                ..Default::default()
            };
            self.originals[0] = None;
            self.invalidate_cards();
        }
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

    pub fn render(&mut self, pixels: &mut [Pixel]) -> Result<()> {
        if pixels.len() != SIDE * SIDE {
            return Err("invalid BGRA buffer".into());
        }
        self.sync_pm25_card();
        for (i, sensor) in SENSORS.into_iter().enumerate() {
            if let Some(n) = self.adjusted_value(i) {
                self.values[i].value = Some(n);
                self.values[i].display = self.app.screen.prefs.units.format(sensor, n);
            }
        }
        let mode = self.app.screen.mode;
        let (visible, level) = self
            .app
            .screen
            .visible_frame(self.app.navigation.motion.now);
        // Keep input, deadlines and the backlight on the logical mode even
        // when drawing the outgoing page or recovering from a failed flip.
        self.app.screen.mode = visible;
        let result = self.render_frame(pixels, level);
        self.app.screen.mode = mode;
        result
    }

    fn render_frame(&mut self, pixels: &mut [Pixel], level: f32) -> Result<()> {
        self.update_saver_motion();
        let eyes = self.app.screen.mode == screen::Mode::Saver && self.app.screen.prefs.eyes;
        let shade = if eyes {
            0
        } else {
            ((1. - level) * 255.).round() as u8
        };
        let began = std::time::Instant::now();
        if !self.gpu_active() {
            self.capture_transition(pixels);
            if self.reuse_transition(pixels) {
                self.paint_offer(pixels);
                return Ok(());
            }
            self.background(pixels);
        }
        if self.gpu_active() {
            self.update_gpu_saver();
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
                if self.app.screen.mode == screen::Mode::Off {
                    return;
                }

                if self.app.screen.mode == screen::Mode::Saver {
                    if eyes {
                        self.paint_eyes(p, level);
                        return;
                    }
                    if self.gpu_active() {
                        self.gpu_saver(p, self.app.screen.prefs.saver);
                        return;
                    }
                    self.saver(p, self.app.screen.prefs.saver);
                    return;
                }
                if self.gpu_active() && self.app.installation_visible() {
                    self.installation_entry(&self.ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::new("installation"),
                    )));
                }
                if self.app.screen.save_error {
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
                        self.app.screen.prefs.locale.text(Key::SaveError),
                        FontId::proportional(24.),
                        Color32::WHITE,
                    );
                }
                if self.power_page(p)
                    || self.installation_page(p)
                    || self.forecast_page(p)
                    || self.tvoc_page(p)
                    || self.offset_page(p)
                    || self.units_page(p)
                    || self.wifi_page(p)
                    || self.language_page(p)
                    || self.about_page(p)
                    || self.update_page(p)
                    || self.location_page(p)
                    || self.weather_page(p)
                    || self.web_page(p)
                    || self.mqtt_page(p)
                    || self.reset_page(p)
                    || self.datetime_page(p)
                    || self.display_page(p)
                    || self.package_page(p)
                {
                    return;
                }
                if matches!(self.app.navigation.page, Page::History | Page::Legend) {
                    self.history_page(p);
                    return;
                }
                if self.app.navigation.page == Page::Menu {
                    self.menu(p);
                    return;
                }
                if self.gpu_active() || self.app.packages.carousel_len() > 0 {
                    self.gpu_home(p);
                    return;
                }
                self.header(p);
                let pos = self
                    .app
                    .navigation
                    .motion
                    .position(self.app.navigation.page.home_index());
                let x = (-720. * pos).round();
                let cached = self.use_cards();
                if cached {
                    self.cached_preparing_icons(p, x);
                } else if pos < 1. {
                    let centers = self.sensors(
                        &p.with_clip_rect(Rect::from_min_max(Pos2::ZERO, pos2(x + 720., 720.))),
                        x,
                    );
                    self.preparing_icons(p, &centers, 0.);
                }
                if !cached && pos > 0. {
                    if self.app.navigation.motion.sliding_light() {
                        self.quick_light(p, x + 720., true);
                    } else {
                        self.quick_buttons(p, x + 720.);
                    }
                }
                self.tvoc_warning(p);
            },
        );
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        if self.gpu_active() {
            return self.present_gpu(prims, &out.textures_delta, out.pixels_per_point);
        }
        self.engine.render(
            &mut BufferMutRef::new(pixels, SIDE, SIDE),
            &prims,
            &out.textures_delta,
            out.pixels_per_point,
        );
        #[cfg(feature = "gpu-bench")]
        self.engine.check()?;
        self.shade_forecast(pixels);
        self.shade_history(pixels);
        self.compose_transition(pixels, began);
        self.compose_saver_motion(pixels);
        self.paint_offer(pixels);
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
