//! Build-time coverage masks for the Eyes clock. No font parsing on the device.
use skrifa::{
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
    FontRef, MetadataProvider,
};
use std::{fmt::Write, fs, path::Path};
use tiny_skia::{FillRule, Mask, PathBuilder, Transform};

#[derive(Default)]
struct Pen(PathBuilder);

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0.quad_to(cx, cy, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

pub fn build(out: &Path) -> std::io::Result<()> {
    const FONT: &str = "assets/fonts/Roboto-Regular.ttf";
    println!("cargo:rerun-if-changed={FONT}");
    let bytes = fs::read(FONT)?;
    let font = FontRef::new(&bytes).expect("Roboto font");
    let outlines = font.outline_glyphs();
    let mut masks = String::from("[");
    for ch in "0123456789:".chars() {
        let glyph = outlines.get(font.charmap().map(ch).unwrap()).unwrap();
        let mut pen = Pen::default();
        glyph
            .draw(
                DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
                &mut pen,
            )
            .unwrap();
        let path = pen.0.finish().unwrap();
        let bounds = path.compute_tight_bounds().unwrap();
        // Fit the ink, not the advance width. Keep the two-column gutters
        // and the narrower 1 even on the smallest (48-cell) display.
        let (width, height) = match ch {
            '1' => (5, 16),
            ':' => (2, 8),
            _ => (9, 16),
        };
        const S: usize = 8;
        let sx = (width * S) as f32 / bounds.width();
        let sy = (height * S) as f32 / bounds.height();
        let transform =
            Transform::from_row(sx, 0., 0., -sy, -bounds.left() * sx, bounds.bottom() * sy);
        let mut mask = Mask::new((width * S) as u32, (height * S) as u32).unwrap();
        mask.fill_path(&path, FillRule::Winding, true, transform);
        let mut coverage = vec![0u8; width * 16];
        for (row, strip) in mask.data().chunks_exact(width * S * S).enumerate() {
            for col in 0..width {
                let ink: u32 = strip
                    .chunks_exact(width * S)
                    .flat_map(|line| &line[col * S..(col + 1) * S])
                    .map(|&v| u32::from(v))
                    .sum();
                let t = ink as f32 / (255 * S * S) as f32;
                coverage[(row + (16 - height) / 2) * width + col] =
                    (255. * t * t * (3. - 2. * t)).round() as u8;
            }
        }
        writeln!(masks, "&{coverage:?},").unwrap();
    }
    masks.push(']');
    fs::write(out.join("clock_glyphs.rs"), masks)
}
