//! Read a single compressed texture without allocating an intermediate image.
use crate::{Result, SIDE};
use miniz_oxide::inflate::decompress_slice_iter_to_slice;
use resvg::tiny_skia::{IntSize, Pixmap};

pub(super) fn decode(mut bytes: &[u8], edge: Option<u16>) -> Result<Pixmap> {
    while let Some((header, rest)) = bytes.split_first_chunk::<9>() {
        let [w0, w1, h0, h1, channels, a, b, c, d] = *header;
        let width = u16::from_le_bytes([w0, w1]);
        let height = u16::from_le_bytes([h0, h1]);
        let len = u32::from_le_bytes([a, b, c, d]) as usize;
        let (data, tail) = rest.split_at_checked(len).ok_or("truncated artwork")?;
        bytes = tail;
        if edge.is_some_and(|size| size != width || size != height) {
            continue;
        }
        let size = IntSize::from_wh(width.into(), height.into()).ok_or("empty artwork")?;
        if usize::from(width.max(height)) > SIDE || !matches!(channels, 1 | 4) {
            return Err("invalid artwork dimensions or format".into());
        }
        let count = usize::from(width) * usize::from(height);
        let mut pixels = vec![0; count * 4];
        let expected = count * usize::from(channels);
        let written = decompress_slice_iter_to_slice(
            &mut pixels[..expected],
            std::iter::once(data),
            true,
            false,
        )
        .map_err(|_| "invalid compressed artwork")?;
        if written != expected {
            return Err("incomplete texture".into());
        }
        if channels == 1 {
            // Expand in reverse so the unused alpha bytes are never overwritten.
            for i in (0..count).rev() {
                let alpha = pixels[i];
                pixels[4 * i..4 * i + 4].fill(alpha);
            }
        }
        return Pixmap::from_vec(pixels, size).ok_or_else(|| "invalid texture".into());
    }
    Err("missing artwork size".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    #[test]
    fn every_texture_matches_the_original_svg_byte_for_byte() {
        let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let packed = Path::new(env!("OUT_DIR")).join("art");
        for folder in ["", "savers", "weather"] {
            for entry in fs::read_dir(sources.join(folder)).unwrap() {
                let entry = entry.unwrap();
                if entry.path().extension().is_none_or(|ext| ext != "svg") {
                    continue;
                }
                let source = fs::read(entry.path()).unwrap();
                let path = packed
                    .join(folder)
                    .join(entry.file_name())
                    .with_extension("bin");
                let bytes = fs::read(&path).unwrap();
                let sizes: &[Option<u16>] = if folder == "weather" {
                    &[Some(48), Some(68), Some(88), Some(90), Some(98), Some(106)]
                } else {
                    &[None]
                };
                for &edge in sizes {
                    let expected = super::super::svg::render(&source, edge, SIDE as u32).unwrap();
                    let actual = decode(&bytes, edge).unwrap();
                    assert_eq!(
                        (actual.width(), actual.height()),
                        (expected.width(), expected.height()),
                        "{path:?} {edge:?}"
                    );
                    assert!(actual.data() == expected.data(), "{path:?} {edge:?}");
                }
            }
        }
    }

    #[test]
    fn reject_missing_truncated_corrupt_and_oversized_textures() {
        let icon = super::super::artwork!("weather/", "clear_day");
        assert!(decode(icon, Some(69)).is_err());
        assert!(decode(&icon[..icon.len() - 1], Some(106)).is_err());
        let mut bad = icon.to_vec();
        bad[9] ^= 0xff;
        assert!(decode(&bad, None).is_err());
        bad.copy_from_slice(icon);
        bad[..2].copy_from_slice(&721u16.to_le_bytes());
        assert!(decode(&bad, None).is_err());
    }
}
