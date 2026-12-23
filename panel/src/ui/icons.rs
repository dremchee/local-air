//! Lazily rasterized Local Air artwork.
use super::*;
use resvg::{tiny_skia, usvg};
use std::{collections::BTreeMap, ops::Index, sync::OnceLock};

pub(super) fn rasterize(bytes: &[u8]) -> Result<tiny_skia::Pixmap> {
    rasterize_at(bytes, None)
}

pub(super) fn rasterize_at(bytes: &[u8], edge: Option<u16>) -> Result<tiny_skia::Pixmap> {
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default())?;
    let native = tree.size();
    let (size, transform) = if let Some(edge) = edge {
        let scale = f32::from(edge) / native.width();
        let size = native.scale_by(scale).ok_or("invalid SVG size")?;
        (
            size.to_int_size(),
            tiny_skia::Transform::from_scale(scale, scale),
        )
    } else {
        (native.to_int_size(), tiny_skia::Transform::default())
    };
    if size.width() > SIDE as u32 || size.height() > SIDE as u32 {
        return Err("SVG exceeds the display".into());
    }
    let mut pixels =
        tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("invalid SVG size")?;
    resvg::render(&tree, transform, &mut pixels.as_mut());
    Ok(pixels)
}

struct Icon {
    bytes: &'static [u8],
    texture: OnceLock<TextureHandle>,
}

pub(super) struct Icons {
    ctx: Context,
    entries: BTreeMap<&'static str, Icon>,
}

impl Icons {
    pub(super) fn new(ctx: &Context) -> Self {
        let mut entries = BTreeMap::new();
        macro_rules! svg {
            ($name:literal $(, $dir:literal)?) => {
                entries.insert(
                    $name,
                    Icon {
                        bytes: include_bytes!(concat!("../../assets/", $($dir,)? $name, ".svg")),
                        texture: OnceLock::new(),
                    },
                );
            };
        }
        svg!("background_table", "savers/");
        svg!("background_content", "savers/");
        svg!("clock_dial", "savers/");
        svg!("small_axis", "savers/");
        svg!("small_background_content", "savers/");
        svg!("minus", "savers/");
        svg!("lattice", "savers/");
        svg!("quick-wifi");
        svg!("quick-wifi-alert");
        svg!("quick-settings");
        svg!("quick-brightness");
        svg!("quick-brightness-auto");
        svg!("back");
        svg!("battery-frame");
        svg!("about");
        svg!("backlight_max");
        svg!("backlight_min");
        svg!("battery");
        svg!("battery_charging");
        svg!("button_history");
        svg!("calibration");
        svg!("checked");
        svg!("confirm");
        svg!("datetime");
        svg!("delete");
        svg!("dropdown");
        svg!("echomode_normal");
        svg!("echomode_passwd");
        svg!("enlarge_left");
        svg!("enlarge_mid");
        svg!("enlarge_right");
        svg!("enter");
        svg!("icon_area");
        svg!("key_delete");
        svg!("key_lower");
        svg!("key_upper");
        svg!("language");
        svg!("loading");
        svg!("loading_small");
        svg!("location");
        svg!("offset");
        svg!("point");
        svg!("poweroff");
        svg!("private");
        svg!("refresh");
        svg!("reset");
        svg!("screen");
        svg!("sensor");
        svg!("signal_lock_1");
        svg!("signal_lock_2");
        svg!("signal_lock_3");
        svg!("signal_lock_4");
        svg!("slider");
        svg!("standard");
        svg!("state_connecting");
        svg!("state_unusable");
        svg!("tvoc_about");
        svg!("unit");
        svg!("upgrade");
        svg!("wifi_disconnected");
        svg!("wifi_signal1");
        svg!("wifi_signal2");
        svg!("wifi_signal3");
        svg!("wifi_signal4");
        svg!("wifi_unusable");
        svg!("navigation");
        svg!("web");
        svg!("temperature");
        svg!("humidity");
        svg!("dialog-air");
        svg!("dialog-install");
        svg!("dialog-success");
        svg!("dialog-clock");
        svg!("dialog-power");
        svg!("dialog-reset");
        svg!("dialog-sensor");
        svg!("dialog-warning");
        svg!("dialog-wifi");
        Self {
            ctx: ctx.clone(),
            entries,
        }
    }
}

// One native size per asset. Tint is applied by the painter, so changing
// color or switching pages never allocates another texture.
impl Index<&str> for Icons {
    type Output = TextureHandle;

    fn index(&self, name: &str) -> &TextureHandle {
        let Icon { bytes, texture } = &self.entries[name];
        texture.get_or_init(|| {
            let pixels = rasterize(bytes).expect("invalid embedded SVG");
            let size = [pixels.width() as usize, pixels.height() as usize];
            let img = egui::ColorImage::from_rgba_premultiplied(size, pixels.data());
            self.ctx
                .load_texture(name, img, egui::TextureOptions::LINEAR)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensor_dot_is_solid_with_no_halo() {
        let pixels = rasterize(include_bytes!("../../assets/savers/lattice.svg")).unwrap();
        for y in 0..50 {
            for x in 0..50 {
                let r = (x as f32 - 24.5).hypot(y as f32 - 24.5);
                let alpha = pixels.pixel(x, y).unwrap().alpha();
                if r <= 16. {
                    assert_eq!(alpha, 255);
                }
                if r >= 18. {
                    assert_eq!(alpha, 0);
                }
            }
        }
    }

    #[test]
    fn embedded_icons_upload_once_at_native_size() {
        let ctx = Context::default();
        let icons = Icons::new(&ctx);
        for (name, entry) in &icons.entries {
            let Icon { texture, .. } = entry;
            assert!(texture.get().is_none(), "{name} loaded ahead of time");
            let frame = || {
                ctx.run_ui(Default::default(), |_| {
                    let _ = icons[name].id();
                })
            };
            let first = frame();
            let id = texture.get().unwrap().id();
            let (_, delta) = first
                .textures_delta
                .set
                .iter()
                .find(|(key, _)| *key == id)
                .unwrap();
            let egui::ImageData::Color(image) = &delta.image;
            let size = match *name {
                "clock_dial" => [720, 720],
                "background_table" => [544, 266],
                "background_content" => [314, 310],
                "small_background_content" => [134, 134],
                "small_axis" => [134, 20],
                "minus" => [37, 57],
                "lattice" => [50, 50],
                "quick-wifi" => [78, 58],
                "quick-wifi-alert" => [72, 54],
                "quick-settings" => [65, 74],
                "quick-brightness" | "quick-brightness-auto" => [80, 80],
                "back" => [60, 60],
                "battery-frame" => [53, 24],
                "state_unusable" => [4, 28],
                "enter" => [15, 26],
                "icon_area" | "point" => [16, 16],
                "battery_charging" => [16, 23],
                "refresh" => [20, 20],
                "dropdown" => [26, 30],
                "key_lower" | "key_upper" => [27, 24],
                "checked" => [32, 23],
                "key_delete" => [32, 24],
                "echomode_normal" | "echomode_passwd" => [33, 33],
                "signal_lock_1" | "signal_lock_2" | "signal_lock_3" | "signal_lock_4"
                | "wifi_disconnected" | "wifi_signal1" | "wifi_signal2" | "wifi_signal3"
                | "wifi_signal4" | "wifi_unusable" => [34, 24],
                "delete" => [34, 36],
                "tvoc_about" => [36, 36],
                "backlight_max" | "backlight_min" => [42, 42],
                "loading_small" | "state_connecting" => [44, 44],
                "sensor" => [50, 50],
                "about" | "battery" | "calibration" | "datetime" | "language" | "location"
                | "offset" | "private" | "reset" | "screen" | "standard" | "unit" | "upgrade" => {
                    [56, 56]
                }
                "confirm" => [60, 60],
                "slider" => [64, 64],
                "button_history" | "poweroff" => [80, 80],
                "enlarge_left" | "enlarge_mid" | "enlarge_right" => [92, 202],
                "loading" => [100, 100],
                "temperature" | "humidity" => [32, 32],
                "web" | "navigation" => [56, 56],
                n if n.starts_with("dialog-") => [88, 88],
                _ => panic!("missing size check for {name}"),
            };
            assert_eq!(image.size, size, "{name}");
            let expected = match *name {
                "clock_dial" => Color32::from_rgb(217, 219, 221),
                "minus" => Color32::from_rgb(244, 244, 241),
                "background_table" => Color32::from_rgb(47, 169, 221),
                "background_content" | "small_background_content" => Color32::from_rgb(41, 42, 44),
                "small_axis" => Color32::from_rgb(7, 8, 9),
                "icon_area" | "point" => Color32::from_rgb(35, 166, 222),
                "button_history" | "refresh" => Color32::from_gray(245),
                "enlarge_left" | "enlarge_mid" | "enlarge_right" => Color32::from_rgb(87, 89, 103),
                _ => Color32::WHITE,
            };
            assert!(
                image.pixels.contains(&expected),
                "{name} missing foreground"
            );
            assert!(
                image.pixels.contains(&Color32::TRANSPARENT),
                "{name} missing transparency"
            );
            let next = frame();
            assert_eq!(icons[name].id(), id);
            assert!(next.textures_delta.set.iter().all(|(key, _)| *key != id));
        }
    }

    #[test]
    fn reject_invalid_or_oversized_svg_before_allocating_pixels() {
        assert!(rasterize(b"").is_err());
        assert!(
            rasterize(br#"<svg xmlns="http://www.w3.org/2000/svg" width="721" height="1"/>"#)
                .is_err()
        );
    }
}
