//! Stock textures and lazily rasterized, embedded Local Air artwork.
use super::*;
use resvg::{tiny_skia, usvg};
use std::{collections::BTreeMap, ops::Index, sync::OnceLock};

pub(super) fn rasterize(bytes: &[u8]) -> Result<tiny_skia::Pixmap> {
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default())?;
    let size = tree.size().to_int_size();
    if size.width() > SIDE as u32 || size.height() > SIDE as u32 {
        return Err("SVG exceeds the display".into());
    }
    let mut pixels =
        tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("invalid SVG size")?;
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixels.as_mut());
    Ok(pixels)
}

/// A package icon at `side` pixels square, drawn white for tinting.
pub(super) fn rasterize_icon(bytes: &[u8], side: u32) -> Result<tiny_skia::Pixmap> {
    let text = std::str::from_utf8(bytes)?.replace("currentColor", "#fff");
    let tree = usvg::Tree::from_data(text.as_bytes(), &usvg::Options::default())?;
    let size = tree.size();
    let scale = side as f32 / size.width().max(size.height());
    let mut pixels = tiny_skia::Pixmap::new(side, side).ok_or("invalid icon size")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    Ok(pixels)
}

enum Icon {
    Png(TextureHandle),
    Svg {
        bytes: &'static [u8],
        texture: OnceLock<TextureHandle>,
    },
}

pub(super) struct Icons {
    ctx: Context,
    entries: BTreeMap<&'static str, Icon>,
}

impl Icons {
    pub(super) fn new(ctx: &Context) -> Self {
        let mut entries = BTreeMap::new();
        macro_rules! svg {
            ($name:literal) => {
                entries.insert(
                    $name,
                    Icon::Svg {
                        bytes: include_bytes!(concat!("../../assets/", $name, ".svg")),
                        texture: OnceLock::new(),
                    },
                );
            };
        }
        svg!("quick-wifi");
        svg!("quick-wifi-alert");
        svg!("quick-settings");
        svg!("quick-brightness");
        svg!("quick-brightness-auto");
        svg!("back");
        svg!("battery-frame");
        svg!("about");
        svg!("addons");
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

    pub(super) fn add_png(&mut self, name: &'static str, bytes: &[u8]) -> Result<()> {
        let (size, data) = rgba(bytes)?;
        let img = egui::ColorImage::from_rgba_unmultiplied(size, &data);
        let texture = self
            .ctx
            .load_texture(name, img, egui::TextureOptions::LINEAR);
        assert!(self.entries.insert(name, Icon::Png(texture)).is_none());
        Ok(())
    }
}

// One native size per asset. Tint is applied by the painter, so changing
// color or switching pages never allocates another texture.
impl Index<&str> for Icons {
    type Output = TextureHandle;

    fn index(&self, name: &str) -> &TextureHandle {
        match &self.entries[name] {
            Icon::Png(texture) => texture,
            Icon::Svg { bytes, texture } => texture.get_or_init(|| {
                let pixels = rasterize(bytes).expect("invalid embedded SVG");
                let size = [pixels.width() as usize, pixels.height() as usize];
                let img = egui::ColorImage::from_rgba_premultiplied(size, pixels.data());
                self.ctx
                    .load_texture(name, img, egui::TextureOptions::LINEAR)
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_icons_upload_once_at_native_size() {
        let ctx = Context::default();
        let icons = Icons::new(&ctx);
        for (name, entry) in &icons.entries {
            let Icon::Svg { texture, .. } = entry else {
                panic!("unexpected stock icon");
            };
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
                "about" | "addons" | "battery" | "calibration" | "datetime" | "language"
                | "location" | "offset" | "private" | "reset" | "screen" | "standard" | "unit"
                | "upgrade" => [56, 56],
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
