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
        svg!("navigation");
        svg!("web");
        svg!("temperature");
        svg!("humidity");
        svg!("dialog-air");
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
            let side = match *name {
                "temperature" | "humidity" => 32,
                "web" | "navigation" => 56,
                n if n.starts_with("dialog-") => 88,
                _ => panic!("missing size check for {name}"),
            };
            assert_eq!(image.size, [side, side]);
            assert!(image.pixels.contains(&Color32::WHITE));
            assert!(image.pixels.contains(&Color32::TRANSPARENT));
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
