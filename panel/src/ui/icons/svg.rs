//! Same rasterizer for build-time artwork, the reference tests and live SVGs.
use resvg::{tiny_skia, usvg};

pub(super) fn render(
    bytes: &[u8],
    edge: Option<u16>,
    limit: u32,
) -> Result<tiny_skia::Pixmap, Box<dyn std::error::Error>> {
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
    if size.width() > limit || size.height() > limit {
        return Err("SVG exceeds the display".into());
    }
    let mut pixels =
        tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("invalid SVG size")?;
    resvg::render(&tree, transform, &mut pixels.as_mut());
    Ok(pixels)
}
