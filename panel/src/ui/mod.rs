//! Rendering and touch screens. Shared controls are in widgets.
pub(crate) mod forecast;
pub mod history;
mod layers;
mod menu;
pub mod mqtt;
pub mod quality;
mod savers;
mod scroll;
pub(crate) mod segments;
pub mod settings;
pub(crate) mod tvoc;
mod web;
mod widgets;
pub mod wifi;

use super::*;
use crate::{locale::Key, wifi_driver::Link};
use egui::{
    pos2, vec2, Align2, Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Painter,
    Pos2, RawInput, Rect, TextureHandle,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use nav::{Navigation, Page, CARDS};
use serde_json::Value;
use settings::offset::sensor_reset::{Sensor, SensorReset};
use std::{collections::BTreeMap, io};

const NAMES: [Key; 5] = [
    Key::Pm25,
    Key::Tvoc,
    Key::Co,
    Key::Humidity,
    Key::Temperature,
];

pub struct Egui {
    ctx: Context,
    engine: EguiSoftwareRender,
    layer: Option<layers::Layer>,
    /// Pixels of the last discarded layer. A card rebuild follows every shown
    /// sample, and reusing this keeps a 4 MB mmap, page faults and memset off
    /// each one.
    spare: Vec<[u8; 4]>,
    scroll_cache: Option<scroll::Cache>,
    digits: Vec<layers::Bitmap>,
    hands: [savers::Hand; 3],
    axis: layers::Bitmap,
    pub nav: Navigation,
    pub battery: Option<u8>,
    pub supply: Option<system::Supply>,
    saver_motion: savers::SaverMotion,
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
    pm25_run: Option<u64>,
    now_ms: i64,
    icons: BTreeMap<&'static str, TextureHandle>,
    values: [Measurement; 5],
    originals: [Option<f64>; 5],
    offsets_applied: bool,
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
fn icon(ctx: &Context, name: &str, bytes: &[u8]) -> Result<TextureHandle> {
    let (size, data) = rgba(bytes)?;
    let img = egui::ColorImage::from_rgba_unmultiplied(size, &data);
    Ok(ctx.load_texture(name, img, egui::TextureOptions::LINEAR))
}

fn din() -> FontFamily {
    FontFamily::Name("din".into())
}

impl Egui {
    pub fn new() -> Result<Self> {
        #[cfg(feature = "device-assets")]
        let assets = device_assets::icons(std::path::Path::new("/data/bin/SnowApp"))?;
        #[cfg(feature = "device-assets")]
        let fonts = [
            FontData::from_owned(std::fs::read("/usr/lib/fonts/Roboto-Regular.ttf")?),
            FontData::from_owned(std::fs::read("/data/lib/DNC57.OTF")?),
        ];
        #[cfg(not(feature = "device-assets"))]
        let fonts = [
            FontData::from_static(include_bytes!("../../private/Roboto-Regular.ttf")),
            FontData::from_static(include_bytes!("../../private/DNC57.otf")),
        ];
        #[cfg(feature = "device-assets")]
        return Self::with_resources(fonts, assets);
        #[cfg(not(feature = "device-assets"))]
        Self::with_resources(fonts)
    }

    fn with_resources(
        [body, digits]: [FontData; 2],
        #[cfg(feature = "device-assets")] assets: device_assets::Icons,
    ) -> Result<Self> {
        #[cfg(feature = "device-assets")]
        macro_rules! png_bytes {
            ($name:literal) => {
                assets
                    .get(concat!($name, ".png"))
                    .ok_or(concat!("missing icon ", $name))?
                    .as_slice()
            };
        }
        #[cfg(not(feature = "device-assets"))]
        macro_rules! png_bytes {
            ($name:literal) => {
                include_bytes!(concat!("../../private/", $name, ".png")).as_slice()
            };
        }
        let ctx = Context::default();
        let mut fonts = FontDefinitions::empty();
        for (name, family, data) in [
            ("body", FontFamily::Proportional, body),
            ("din", din(), digits),
        ] {
            fonts.font_data.insert(name.into(), data.into());
            fonts.families.insert(family, vec![name.into()]);
        }
        fonts
            .families
            .insert(FontFamily::Monospace, vec!["body".into()]);
        // Use the firmware font in place, never bundle it in the executable.
        #[cfg(target_os = "linux")]
        let han = "/usr/lib/fonts/SourceHanSansCN-Regular.otf";
        #[cfg(not(target_os = "linux"))]
        let han = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/private/SourceHanSansCN-Regular.otf"
        );
        let mut nav = Navigation::co2();
        if let Ok(data) = std::fs::read(han) {
            fonts
                .font_data
                .insert("han".into(), FontData::from_owned(data).into());
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .push("han".into());
            nav.cjk = true;
        }
        ctx.set_fonts(fonts);
        let mut icons = BTreeMap::new();
        icons.insert(
            "openweather",
            icon(
                &ctx,
                "openweather",
                include_bytes!("forecast/openweather.png"),
            )?,
        );
        macro_rules! load_icons {
            ($($name:literal),+) => {$(
                icons.insert($name,icon(&ctx,$name,png_bytes!($name))?);
            )+}
        }
        load_icons!(
            "background_table",
            "icon_area",
            "point",
            "background_content",
            "clock_dial",
            "small_axis",
            "small_background_content",
            "minus",
            "date_background",
            "lattice",
            "button_lightOff",
            "dropdown",
            "backlight_min",
            "backlight_max",
            "slider",
            "confirm",
            "checked",
            "enter",
            "wifi_signal1",
            "wifi_signal2",
            "wifi_signal3",
            "wifi_signal4",
            "wifi_unusable",
            "button_wifiAbnormal",
            "wifi_disconnected",
            "battery_background",
            "battery_charging",
            "loading",
            "poweroff",
            "delete",
            "key_delete",
            "button_history",
            "refresh",
            "tvoc_about",
            "back",
            "button_wifiNormal",
            "button_lightOn",
            "signal_lock_1",
            "signal_lock_2",
            "signal_lock_3",
            "signal_lock_4",
            "signal_unlock_1",
            "signal_unlock_2",
            "signal_unlock_3",
            "signal_unlock_4",
            "state_connected",
            "state_unusable",
            "loading_small",
            "state_connecting",
            "echomode_normal",
            "echomode_passwd",
            "key_upper",
            "key_lower",
            "enlarge_mid",
            "enlarge_left",
            "enlarge_right",
            "cancel_normal",
            "button_setting",
            "qingpingApp",
            "qingpingIoTApp",
            "automation",
            "upgrade",
            "screen",
            "calibration",
            "offset",
            "standard",
            "unit",
            "battery",
            "datetime",
            "location",
            "sensor",
            "language",
            "reset",
            "about",
            "private"
        );
        Ok(Self {
            layer: None,
            spare: Vec::new(),
            scroll_cache: None,
            digits: [
                png_bytes!("0"),
                png_bytes!("1"),
                png_bytes!("2"),
                png_bytes!("3"),
                png_bytes!("4"),
                png_bytes!("5"),
                png_bytes!("6"),
                png_bytes!("7"),
                png_bytes!("8"),
                png_bytes!("9"),
            ]
            .into_iter()
            .map(layers::Bitmap::load)
            .collect::<Result<_>>()?,
            hands: [
                savers::Hand::new(&ctx, "hour", png_bytes!("hour_hand"))?,
                savers::Hand::new(&ctx, "minute", png_bytes!("minute_hand"))?,
                savers::Hand::new(&ctx, "second", png_bytes!("second_hand"))?,
            ],
            axis: layers::Bitmap::load(png_bytes!("axis"))?,
            ctx,
            icons,
            engine: EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false),
            nav,
            battery: None,
            supply: None,
            saver_motion: Default::default(),
            link: Link::Online(Some(4)),
            wifi_icon: "wifi_signal4",

            series: [None, None],
            series_session: 0,
            history_loading: false,
            simulated: false,
            history_day_offset: false,
            history_day_starts: false,
            history_display: false,
            sensor_resets: [None; 2],
            tvoc_startup: None,
            pm25_run: None,
            now_ms: 0,
            values: Default::default(),
            originals: [None; 5],
            offsets_applied: false,
        })
    }

    /// Compare the visible timers on all five cards. The collector already subtracts time
    /// since the last sample, including when the wall clock is unavailable.
    pub fn countdown_changed(&self, state: &Value) -> bool {
        if self.nav.screen.mode != screen::Mode::Active || self.nav.power != system::Power::Closed {
            return false;
        }
        if self.nav.page == Page::Offset(offset::View::ResetTvoc) {
            return self.tvoc_startup != tvoc::Startup::read(state);
        }
        if self.nav.page != Page::Sensors {
            return false;
        }
        let seconds = |ms: u64| ms.div_ceil(1000);
        KEYS.iter().enumerate().any(|(i, &key)| {
            self.values[i].remaining_ms.map(seconds)
                != Measurement::remaining(key, &state["sensors"][key]).map(seconds)
        })
    }

    pub fn update(&mut self, s: &Value) -> Result<()> {
        // A regular snapshot never authorizes interactive simulation, even
        // when replaying a scripted reset with a confirmation on screen.
        #[cfg(feature = "reset-sim")]
        {
            self.nav.reset_demo = None;
        }
        self.values = decode(s)?.1;
        self.pm25_run = s["sensors"]["pm25"]["pm25_run"].as_u64();
        self.nav.about.observe(s);
        let had_summary = self.nav.has_summary();
        self.nav.forecast_update(s);
        self.nav
            .update_time_sync(s["time_sync"].as_str(), s["time_sync_error"].as_str());
        self.sensor_resets = [None; 2];
        if s["simulated"] == true && s["scenario"] == "reset" {
            for sensor in Sensor::ALL {
                let i = sensor.measurement_index();
                let reset = SensorReset::parse(&s["reset"][KEYS[i]], sensor);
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
        self.tvoc_startup = tvoc::Startup::read(s);
        self.nav.tvoc.observe(&self.values[1]);
        self.nav.sync_tvoc_warning();
        self.nav.indices = history::Indices::read(s, &self.values);
        self.invalidate_cards();
        self.originals = self.values.each_ref().map(|m| m.value);
        self.offsets_applied = s["offsets_applied"] == true;
        self.now_ms = s["now_ms"].as_i64().unwrap_or_default();
        self.simulated = s["simulated"] == true;
        let display = !self.simulated && s["history_display"] == true;
        if display != self.history_display {
            self.clear_history();
            self.history_display = display;
        }
        self.history_day_offset = !self.simulated && s["history_day_offset"] == true;
        self.history_day_starts = !self.simulated && s["history_day_starts"] == true;
        if s["clock_available"] == false {
            self.nav.sync_display_time(None);
            self.clear_history();
        } else {
            let screen = &mut self.nav.screen;
            screen.clock_unavailable = false;
            // Demo packets carry elapsed sensor time plus a checked civil
            // clock. Keep now_ms relative for the indoor history cursor.
            let demo = self.nav.forecast.demo_clock();
            screen.unix = demo.unwrap_or(self.now_ms / 1000) + screen.prefs.correction;
        }
        if had_summary {
            self.nav.reconcile_summary();
        }
        Ok(())
    }

    fn image(&self, p: &Painter, key: &str, x: f32, y: f32) {
        let icon = &self.icons[key];
        p.image(
            icon.id(),
            Rect::from_min_size(pos2(x, y), icon.size_vec2()),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    }

    /// The icon, TVOC warning and idle timers all use the last confirmed supply.
    pub fn update_supply(&mut self, status: &str) -> bool {
        let Some(supply) = system::Supply::parse(status) else {
            return false;
        };
        let changed = self.supply.replace(supply) != Some(supply);
        self.nav.tvoc.battery = supply == system::Supply::Battery;
        self.nav.sync_tvoc_warning() || (changed && self.nav.screen.mode == screen::Mode::Active)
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

    fn header(&self, p: &Painter) {
        let white = Color32::WHITE;
        if self.link == Link::Online(None) {
            // The driver reported association without a usable signal reading.
            let icon = &self.icons[self.wifi_icon];
            p.image(
                icon.id(),
                Rect::from_min_size(pos2(24., 24.), icon.size_vec2()),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::from_white_alpha(100),
            );
        } else {
            self.image(p, self.wifi_icon, 24., 24.);
        }
        self.image(p, "battery_background", 643., 24.);
        let mut right = 633.;
        if self.supply == Some(system::Supply::Charging) {
            self.image(p, "battery_charging", 617., 25.);
            right -= 26.;
        }
        if let Some(battery) = self.battery {
            if self.nav.screen.prefs.percent {
                p.text(
                    pos2(right, 36.),
                    Align2::RIGHT_CENTER,
                    format!("{battery}%"),
                    FontId::proportional(30.),
                    white,
                );
            }
            if battery > 0 {
                p.rect_filled(
                    Rect::from_min_size(pos2(648., 29.), vec2(battery.min(100) as f32 * 0.4, 14.)),
                    3.,
                    if self.supply == Some(system::Supply::Charging) {
                        Color32::from_rgb(0, 230, 118)
                    } else {
                        white
                    },
                );
            }
        } else {
            // Distinguish an unavailable reading from a measured 0%.
            p.rect_filled(
                Rect::from_center_size(pos2(668., 36.), vec2(16., 3.)),
                1.,
                white,
            );
        }
        let selected = self.nav.motion.dot(self.nav.page.home_index());
        let first = if self.nav.has_summary() { -1 } else { 0 };
        let center = if first == 0 { 351. } else { 360. };
        for index in first..=1 {
            let x = center + 18. * index as f32;
            let weight = (1. - (index as f32 - selected).abs()).max(0.);
            p.circle_filled(
                pos2(x, 36.),
                5.,
                Color32::from_white_alpha((76. + 166. * weight) as u8),
            );
        }
        if self.nav.page == Page::Summary {
            return;
        }
        p.text(
            pos2(66., 36.),
            Align2::LEFT_CENTER,
            self.header_clock(),
            FontId::proportional(30.),
            white,
        );
    }

    fn display_time(&self) -> Option<time::OffsetDateTime> {
        let screen = &self.nav.screen;
        if screen.clock_unavailable {
            return None;
        }
        if self.simulated && self.nav.forecast.demo_clock().is_none() {
            time::OffsetDateTime::from_unix_timestamp(self.now_ms.div_euclid(1000)).ok()
        } else {
            Some(screen.prefs.clock.local(screen.unix))
        }
    }

    fn header_clock(&self) -> String {
        let Some(local) = self.display_time() else {
            return crate::datetime::NO_CLOCK.into();
        };
        let prefs = &self.nav.screen.prefs;
        prefs
            .clock
            .localized_time(prefs.locale, local.hour(), local.minute())
    }
    fn quick_buttons(&self, p: &Painter, dx: f32) {
        let icon = if self.link == Link::NoAddress {
            "button_wifiAbnormal"
        } else {
            "button_wifiNormal"
        };
        self.image(p, icon, 124. + dx, 327.);
        self.image(p, "button_setting", 529. + dx, 319.);
        self.quick_light(p, dx, false);
    }
    fn sensors(&self, painter: &Painter, dx: f32) -> Vec<Pos2> {
        let mut spinners = Vec::new();
        let progress = self.nav.motion.card();
        let step = self.nav.motion.card_step as f32;
        // AirDatasView2 places the spare delegate outside the clipped grid.
        let path = [
            (202.5, 220.),
            (30., 433.),
            (30., 583.),
            (375., 583.),
            (375., 433.),
        ];
        let white = Color32::WHITE;
        let grey = Color32::from_rgb(135, 136, 151);
        let normal = FontFamily::Proportional;
        for (offset, x, y) in std::iter::once((0, 30., 100.)).chain(CARDS) {
            let i = (self.nav.selected + offset) % 5;
            let big = offset == 0;
            let mut painter = painter.clone();
            let (x, y) = if big {
                if progress < 1. {
                    painter.multiply_opacity(progress);
                }
                (x + dx - 200. * step.signum() * (1. - progress), y)
            } else {
                painter.set_clip_rect(
                    Rect::from_min_max(pos2(dx, 430.), pos2(dx + 720., 720.))
                        .intersect(painter.clip_rect()),
                );
                let at = (offset as f32 + step * (1. - progress)).rem_euclid(5.);
                let (a, b) = path[at as usize % 5];
                let (c, d) = path[(at as usize + 1) % 5];
                (a + dx + (c - a) * at.fract(), b + (d - b) * at.fract())
            };
            let p = &painter;
            let text = |x, y, size, font, s: &str, color| {
                p.text(
                    pos2(x, y),
                    Align2::LEFT_CENTER,
                    s,
                    FontId::new(size, font),
                    color,
                )
            };
            let locale = self.nav.screen.prefs.locale;
            let name = locale.text(NAMES[i]);
            let unit = self.nav.screen.prefs.units.localized_label(i, locale);
            let value = &self.values[i];
            let (bar, message) = value
                .value
                .map(|v| quality::grade(KEYS[i], v, self.nav.screen.prefs.units.china))
                .unwrap_or((quality::INACTIVE, value.message()));
            let active = !value.display.is_empty();
            let tvoc_init = i == 1 && self.nav.tvoc.initializing;
            let val = if active {
                value.display.as_str()
            } else if !tvoc_init && value.state == "preparing" {
                "0"
            } else {
                "--"
            };
            let label = text(
                x + 4.,
                y + if big { 20. } else { 15. },
                if big { 36. } else { 30. },
                normal.clone(),
                name,
                white,
            );
            if !big {
                let left = label.right() + if i == 2 { 34. } else { 20. };
                if let Some(ms) = value.remaining_ms {
                    let timer = crate::app::measurements::countdown(ms);
                    p.text(
                        pos2(left, y + 15.),
                        Align2::LEFT_CENTER,
                        &timer,
                        widgets::fit_font(p, &timer, 24., x + 315. - left),
                        grey,
                    );
                } else if value.state == "preparing" && !tvoc_init {
                    spinners.push(pos2(left + 10., y + 15.));
                }
            }
            if i == 2 {
                text(label.right() + 1., y + 27., 22., normal.clone(), "2", white);
            }
            let size = if !big {
                60.
            } else if val.len() > 4 {
                164.
            } else {
                200.
            };
            let digits = text(
                x + if big { -9. } else { 4. },
                y + if big { 143. } else { 63. },
                size,
                din(),
                val,
                if active { white } else { grey },
            );
            let unit_rect = text(
                digits.right() + if big { 20. } else { 15. },
                y + if big { 191. } else { 71. },
                if big { 36. } else { 30. },
                normal.clone(),
                unit,
                grey,
            );
            if big {
                if progress >= 1. {
                    let bounds = Rect::from_min_max(
                        pos2(digits.left() - dx, 172.),
                        pos2((unit_rect.right() - dx).min(585.), 313.),
                    );
                    self.nav.reading_bounds.set(Some((i, bounds)));
                }
                self.image(p, "button_history", x + 580., self.nav.history_button_y());
                if let (Some(indices), Some(index)) =
                    (self.nav.indices, history::Index::for_card(i))
                {
                    self.secondary_reading(p, x, index, indices.get(index));
                }
                let caption = value.card_message(
                    locale,
                    if tvoc_init {
                        Key::SensorResetRunning
                    } else {
                        message
                    },
                );
                let bounds = p.text(
                    pos2(x + 4., 359.),
                    Align2::LEFT_CENTER,
                    &caption,
                    widgets::fit_font(p, &caption, 30., if tvoc_init { 596. } else { 652. }),
                    if active { white } else { grey },
                );
                if tvoc_init {
                    let left = bounds.right().round() + 20.;
                    self.image(p, "tvoc_about", left, 341.);
                    if progress >= 1. {
                        self.nav.tvoc.help.set(Some(
                            Rect::from_min_size(pos2(left - dx, 341.), vec2(36., 36.)).expand(20.),
                        ));
                    }
                }
            }
            p.rect_filled(
                Rect::from_min_size(
                    pos2(x, y + if big { 294. } else { 98. }),
                    vec2(if big { 660. } else { 315. }, 6.),
                ),
                3.,
                bar,
            );
        }
        spinners
    }

    fn preparing_icons(&self, p: &Painter, centers: &[Pos2], dx: f32) {
        if centers.is_empty() {
            return;
        }
        let p = p.with_clip_rect(Rect::from_min_size(pos2(dx, 430.), vec2(720., 290.)));
        for &center in centers {
            self.spinner(&p, center + vec2(dx, 0.), "refresh", 20., 2000);
        }
    }

    /// Warm the glyph atlas in the same BGRA buffer. Do not present these frames.
    /// Return to the real selection even if rendering fails.
    pub fn prepare_cards(&mut self, pixels: &mut [Pixel]) -> Result<()> {
        let selected = self.nav.selected;
        for index in 1..KEYS.len() {
            self.nav.selected = (selected + index) % KEYS.len();
            let frame = self.render(pixels);
            self.nav.selected = selected;
            frame?;
        }
        self.render(pixels)
    }

    fn adjusted_value(&self, i: usize) -> Option<f64> {
        self.originals[i].map(|raw| {
            if self.offsets_applied {
                raw
            } else {
                self.nav.screen.prefs.offsets.apply(i, raw)
            }
        })
    }

    // The local switch is immediate. Old snapshots may still be in flight
    // for several seconds, even after the worker has stopped the previous run.
    fn sync_pm25_card(&mut self) {
        if self.simulated || !self.nav.can_pm25 || self.nav.screen.save_error {
            return;
        }
        let prefs = &self.nav.screen.prefs;
        let state = if !prefs.pm25_enabled {
            "disabled"
        } else if self.values[0].state == "disabled"
            || self.pm25_run.is_some_and(|run| run != prefs.pm25_run)
        {
            "preparing"
        } else {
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

    pub fn render(&mut self, pixels: &mut [Pixel]) -> Result<()> {
        if pixels.len() != SIDE * SIDE {
            return Err("invalid BGRA buffer".into());
        }
        self.sync_pm25_card();
        for i in 0..KEYS.len() {
            if let Some(n) = self.adjusted_value(i) {
                self.values[i].value = Some(n);
                self.values[i].display = self.nav.screen.prefs.units.format(i, n);
            }
        }
        self.update_saver_motion();
        self.background(pixels);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(SIDE as f32, SIDE as f32));
        let out = self.ctx.run_ui(
            RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let p = ui.painter();
                if self.nav.screen.mode == screen::Mode::Off {
                    return;
                }

                if self.nav.screen.mode == screen::Mode::Saver {
                    self.saver(p, self.nav.screen.prefs.saver);
                    return;
                }
                if self.nav.screen.save_error {
                    let fg = self.ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::new("save error"),
                    ));
                    fg.rect_filled(
                        Rect::from_min_size(pos2(146., 4.), vec2(428., 40.)),
                        8.,
                        Color32::from_rgb(105, 30, 42),
                    );
                    fg.text(
                        pos2(360., 24.),
                        Align2::CENTER_CENTER,
                        self.nav.screen.prefs.locale.text(Key::SaveError),
                        FontId::proportional(24.),
                        Color32::WHITE,
                    );
                }
                if self.power_page(p)
                    || self.forecast_page(p)
                    || self.tvoc_page(p)
                    || self.offset_page(p)
                    || self.units_page(p)
                    || self.wifi_page(p)
                    || self.language_page(p)
                    || self.about_page(p)
                    || self.services_page(p)
                    || self.location_page(p)
                    || self.weather_page(p)
                    || self.web_page(p)
                    || self.mqtt_page(p)
                    || self.reset_page(p)
                    || self.datetime_page(p)
                    || self.display_page(p)
                {
                    return;
                }
                if matches!(self.nav.page, Page::History | Page::Legend) {
                    self.history_page(p);
                    return;
                }
                if self.nav.page == Page::Menu {
                    self.menu(p);
                    return;
                }
                self.header(p);
                let pos = self.nav.motion.position(self.nav.page.home_index());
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
                    if self.nav.motion.sliding_light() {
                        self.quick_light(p, x + 720., true);
                    } else {
                        self.quick_buttons(p, x + 720.);
                    }
                }
                self.tvoc_warning(p);
            },
        );
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        self.engine.render(
            &mut BufferMutRef::new(pixels, SIDE, SIDE),
            &prims,
            &out.textures_delta,
            out.pixels_per_point,
        );
        self.compose_saver_motion(pixels);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
