use crate::{app::forecast::data::Sky, ui::icons};
use egui::{Color32, ColorImage, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2};

pub(super) fn draw(p: &Painter, center: Pos2, size: u16, sky: Sky) {
    macro_rules! svg {
        ($name:literal) => {
            (
                $name,
                include_bytes!(concat!("../../../assets/weather/", $name, ".svg")).as_slice(),
            )
        };
    }
    let (name, bytes) = match sky {
        Sky::Unknown => return,
        Sky::Sun => svg!("clear_day"),
        Sky::Moon => svg!("clear_night"),
        Sky::Cloud => svg!("cloudy"),
        Sky::PartlyCloudy => svg!("partly_cloudy_day"),
        Sky::PartlyCloudyNight => svg!("partly_cloudy_night"),
        Sky::Rain => svg!("rain"),
        Sky::Snow => svg!("snow"),
        Sky::Sleet => svg!("sleet"),
        Sky::Fog => svg!("fog"),
        Sky::Haze => svg!("haze"),
        Sky::Wind => svg!("wind"),
    };
    // Each display context keeps one texture per condition and layout size.
    let key = Id::new(("weather", name, size));
    let ctx = p.ctx();
    let texture = ctx
        .data(|data| data.get_temp::<TextureHandle>(key))
        .unwrap_or_else(|| {
            let pixels = icons::rasterize_at(bytes, Some(size)).expect("invalid weather SVG");
            let image = ColorImage::from_rgba_premultiplied([usize::from(size); 2], pixels.data());
            let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
            ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
            texture
        });
    p.image(
        texture.id(),
        Rect::from_center_size(center, Vec2::splat(f32::from(size))),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
        Color32::WHITE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_upload_once_per_layout_size() {
        let ctx = egui::Context::default();
        let skies = [
            Sky::Sun,
            Sky::Moon,
            Sky::PartlyCloudy,
            Sky::PartlyCloudyNight,
            Sky::Cloud,
            Sky::Rain,
            Sky::Snow,
            Sky::Sleet,
            Sky::Fog,
            Sky::Haze,
            Sky::Wind,
        ];
        for size in [68, 88, 90, 98, 106] {
            let frame = || {
                ctx.run_ui(Default::default(), |ui| {
                    for sky in skies {
                        draw(ui.painter(), Pos2::ZERO, size, sky);
                    }
                    draw(ui.painter(), Pos2::ZERO, size, Sky::Unknown);
                })
            };
            let first = frame();
            let textures = first
                .textures_delta
                .set
                .iter()
                .filter(|(id, _)| *id != egui::TextureId::default());
            assert_eq!(textures.clone().count(), skies.len());
            for (_, delta) in textures {
                let egui::ImageData::Color(image) = &delta.image;
                assert_eq!(image.size, [usize::from(size); 2]);
                assert!(image.pixels.iter().any(|pixel| pixel.a() == 255));
            }
            assert!(frame().textures_delta.set.is_empty());
        }
    }
}
