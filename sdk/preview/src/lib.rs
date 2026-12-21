//! The browser preview of `lair dev`. It checks an add-on given as its
//! files and draws its screens at 720 × 720 with [air-addon-ui], the layout
//! code of the panel, and the same software renderer. The page supplies the
//! fonts, the files, the readings and the language.
//!
//! [`Preview`] is plain Rust and tested natively. `wasm.rs` exports it to
//! the page as a few C functions over the module memory.
use air_addon_ui::{Host, Shown, View, BODY, CAROUSEL_BODY};
use air_package::{Kind, Package, Problem, Value};
use air_sensors::Sensor;
use egui::{
    vec2, Color32, Context, FontData, FontDefinitions, FontFamily, Pos2, RawInput, Rect,
    TextureHandle, TextureId,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;

#[cfg(target_arch = "wasm32")]
mod wasm;

/// The side of the CGS1 screen in pixels.
pub const SIDE: usize = 720;

const BACK: &[u8] = include_bytes!("../../../panel/assets/back.svg");

/// The readings in the order of the panel.
pub const SENSORS: [Sensor; 5] = [
    Sensor::Pm25,
    Sensor::Tvoc,
    Sensor::Co2,
    Sensor::Humidity,
    Sensor::Temperature,
];

/// The add-on shown, with the values of its settings.
struct Loaded {
    package: Package,
    values: Vec<Value>,
    icons: BTreeMap<(String, u32), TextureHandle>,
}

pub struct Preview {
    ctx: Context,
    engine: EguiSoftwareRender,
    back: TextureHandle,
    files: BTreeMap<String, Vec<u8>>,
    /// The last add-on that passed the check.
    shown: Option<Loaded>,
    /// The problems of the last check, empty when it passed.
    problems: Vec<Problem>,
    /// Current readings in the order of [`SENSORS`]. `None` is no data.
    pub readings: [Option<f64>; 5],
    pub russian: bool,
    pub screen: usize,
    /// Draw the screen as the home carousel shows it, without its header.
    pub carousel: bool,
    pixels: Vec<[u8; 4]>,
}

/// White SVG pixels at `side`, as the panel rasterizes icons.
fn rasterize(bytes: &[u8], side: u32) -> Option<egui::ColorImage> {
    let text = std::str::from_utf8(bytes)
        .ok()?
        .replace("currentColor", "#fff");
    let tree = resvg::usvg::Tree::from_data(text.as_bytes(), &Default::default()).ok()?;
    let size = tree.size();
    let scale = side as f32 / size.width().max(size.height());
    let mut pixels = resvg::tiny_skia::Pixmap::new(side, side)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    let size = [side as usize, side as usize];
    Some(egui::ColorImage::from_rgba_premultiplied(
        size,
        pixels.data(),
    ))
}

impl Preview {
    /// A preview with the body font and the digits font of the panel.
    pub fn new(body: Vec<u8>, digits: Vec<u8>) -> Self {
        let ctx = Context::default();
        let mut fonts = FontDefinitions::empty();
        for (name, family, data) in [
            ("body", FontFamily::Proportional, body),
            ("din", air_ui::text::digits(), digits),
        ] {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(data).into());
            fonts.families.insert(family, vec![name.into()]);
        }
        fonts
            .families
            .insert(FontFamily::Monospace, vec!["body".into()]);
        ctx.set_fonts(fonts);
        let image = rasterize(BACK, 60).expect("the back icon draws");
        let back = ctx.load_texture("back", image, egui::TextureOptions::LINEAR);
        Self {
            ctx,
            engine: EguiSoftwareRender::new(ColorFieldOrder::Rgba).with_caching(false),
            back,
            files: BTreeMap::new(),
            shown: None,
            problems: Vec::new(),
            readings: [Some(12.), Some(80.), Some(640.), Some(45.), Some(22.5)],
            russian: false,
            screen: 0,
            carousel: false,
            pixels: vec![[0; 4]; SIDE * SIDE],
        }
    }

    pub fn set_file(&mut self, path: &str, bytes: Vec<u8>) {
        self.files.insert(path.to_owned(), bytes);
    }

    pub fn clear_files(&mut self) {
        self.files.clear();
    }

    /// Check the files. A valid add-on replaces the shown one, so a broken
    /// edit keeps the last good screens. A setting keeps its value while
    /// its schema stays the same.
    pub fn load(&mut self) -> bool {
        let package = match Package::from_files(&self.files) {
            Ok(package) => package,
            Err(problems) => {
                self.problems = problems;
                return false;
            }
        };
        let old = self.shown.take();
        let values = package
            .settings
            .items
            .iter()
            .map(|setting| {
                old.as_ref()
                    .and_then(|old| {
                        let at = old
                            .package
                            .settings
                            .items
                            .iter()
                            .position(|s| s == setting)?;
                        old.values.get(at).cloned()
                    })
                    .unwrap_or_else(|| setting.default_value())
            })
            .collect();
        let mut icons = BTreeMap::new();
        for screen in &package.screens {
            for (file, size, _) in air_addon_ui::icons(&screen.body) {
                let key = (file, size as u32);
                if icons.contains_key(&key) {
                    continue;
                }
                let Some(image) = self.files.get(&key.0).and_then(|b| rasterize(b, key.1)) else {
                    continue;
                };
                let texture = self
                    .ctx
                    .load_texture("icon", image, egui::TextureOptions::LINEAR);
                icons.insert(key, texture);
            }
        }
        self.screen = self.screen.min(package.screens.len().saturating_sub(1));
        self.shown = Some(Loaded {
            package,
            values,
            icons,
        });
        self.problems.clear();
        true
    }

    /// The result of the last check and what the page can show: the
    /// problems, or the screens and settings of the add-on.
    pub fn report(&self) -> Json {
        let errors: Vec<_> = self
            .problems
            .iter()
            .map(|p| json!({"code": p.code, "file": p.file, "path": p.path, "message": p.message}))
            .collect();
        let shown = self.shown.as_ref().map(|shown| {
            let package = &shown.package;
            let screens: Vec<_> = package
                .screens
                .iter()
                .map(|s| s.title.get(self.russian))
                .collect();
            let toggles: Vec<_> = package
                .settings
                .items
                .iter()
                .zip(&shown.values)
                .enumerate()
                .filter_map(|(index, (setting, value))| match value {
                    Value::Toggle(on) => Some(json!({
                        "index": index,
                        "label": setting.label.get(self.russian),
                        "on": on,
                    })),
                    _ => None,
                })
                .collect();
            json!({
                "id": package.manifest.id,
                "version": package.manifest.version.to_string(),
                "screens": screens,
                "toggles": toggles,
            })
        });
        json!({"ok": self.problems.is_empty(), "errors": errors, "shown": shown})
    }

    /// Flip the toggle setting at `index`.
    pub fn toggle(&mut self, index: usize) {
        let Some(shown) = self.shown.as_mut() else {
            return;
        };
        let is_toggle = matches!(
            shown.package.settings.items.get(index).map(|s| &s.kind),
            Some(Kind::Toggle { .. })
        );
        if let (true, Some(Value::Toggle(on))) = (is_toggle, shown.values.get_mut(index)) {
            *on = !*on;
        }
    }

    /// Draw the current screen and return its RGBA pixels, row by row.
    pub fn render(&mut self) -> &[[u8; 4]] {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(SIDE as f32, SIDE as f32),
            )),
            ..Default::default()
        };
        let back = air_ui::icon::Icon {
            texture: self.back.id(),
            size: vec2(60., 60.),
            tint: Color32::WHITE,
        };
        let (shown, russian, screen, carousel, readings) = (
            self.shown.as_ref(),
            self.russian,
            self.screen,
            self.carousel,
            &self.readings,
        );
        let out = self.ctx.run_ui(input, |ui| {
            let p = ui.painter();
            p.rect_filled(p.clip_rect(), 0., air_ui::color::BACKGROUND);
            let Some(shown) = shown else {
                return;
            };
            let Some(title) = shown.package.screens.get(screen).map(|s| &s.title) else {
                return;
            };
            let area = if carousel {
                CAROUSEL_BODY
            } else {
                air_ui::widget::Header::new(title.get(russian), back).paint(p);
                BODY
            };
            View {
                package: &shown.package,
                values: &shown.values,
                russian,
                host: &PreviewHost {
                    icons: &shown.icons,
                    readings,
                    russian,
                },
            }
            .paint_screen(p, screen, area);
        });
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        self.engine.render(
            &mut BufferMutRef::new(&mut self.pixels, SIDE, SIDE),
            &prims,
            &out.textures_delta,
            out.pixels_per_point,
        );
        &self.pixels
    }
}

/// Sample readings and the icons of the previewed add-on.
struct PreviewHost<'a> {
    icons: &'a BTreeMap<(String, u32), TextureHandle>,
    readings: &'a [Option<f64>; 5],
    russian: bool,
}

/// The names of the readings as the panel shows them.
fn name(sensor: Sensor, russian: bool) -> &'static str {
    match (sensor, russian) {
        (Sensor::Pm25, _) => "PM2.5",
        (Sensor::Tvoc, _) => "TVOC",
        (Sensor::Co2, _) => "CO",
        (Sensor::Humidity, false) => "Humidity",
        (Sensor::Humidity, true) => "Влажность",
        (Sensor::Temperature, false) => "Temperature",
        (Sensor::Temperature, true) => "Температура",
    }
}

/// The bar color of a reading: green, yellow, orange, red and maroon by
/// band, like the panel's air quality grades.
fn bar(sensor: Sensor, value: f64) -> Color32 {
    const GREEN: Color32 = Color32::from_rgb(0x00, 0xe4, 0x00);
    const YELLOW: Color32 = Color32::from_rgb(0xff, 0xd6, 0x00);
    const ORANGE: Color32 = Color32::from_rgb(0xff, 0x7e, 0x00);
    const RED: Color32 = Color32::from_rgb(0xff, 0x00, 0x00);
    const MAROON: Color32 = Color32::from_rgb(0x7e, 0x00, 0x23);
    const CYAN: Color32 = Color32::from_rgb(0x00, 0xe5, 0xff);
    let colors: &[Color32] = match sensor {
        Sensor::Co2 => &[GREEN, YELLOW, RED, MAROON],
        Sensor::Tvoc => &[GREEN, GREEN, YELLOW, RED, MAROON],
        Sensor::Temperature => &[CYAN, CYAN, GREEN, YELLOW, ORANGE],
        Sensor::Humidity => &[ORANGE, YELLOW, GREEN, CYAN, CYAN],
        Sensor::Pm25 => &[GREEN, YELLOW, ORANGE, RED, MAROON, MAROON],
    };
    let band = sensor
        .bands(air_sensors::Standard::Us)
        .iter()
        .position(|limit| value <= *limit)
        .unwrap_or(colors.len() - 1);
    colors[band.min(colors.len() - 1)]
}

impl Host for PreviewHost<'_> {
    fn reading(&self, key: &str) -> Option<Shown> {
        let i = SENSORS.iter().position(|s| s.key() == key)?;
        let sensor = SENSORS[i];
        let value = self.readings[i];
        let decimals = usize::from(sensor == Sensor::Temperature);
        Some(Shown {
            name: name(sensor, self.russian).to_owned(),
            subscript: (sensor == Sensor::Co2).then_some("2"),
            value: value.map_or_else(String::new, |v| format!("{v:.decimals$}")),
            unit: sensor.unit().to_owned(),
            bar: value.map_or(air_ui::color::READING_INACTIVE, |v| bar(sensor, v)),
        })
    }

    fn icon(&self, file: &str, size: u32) -> Option<TextureId> {
        self.icons
            .get(&(file.to_owned(), size))
            .map(TextureHandle::id)
    }
}

#[cfg(test)]
mod tests;
