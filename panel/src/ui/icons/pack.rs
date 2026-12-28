//! Build script only. One zlib stream per native texture, including each
//! weather size. The LCD can inflate just the variant that it needs.
#[path = "svg.rs"]
mod svg;

use miniz_oxide::deflate::compress_to_vec_zlib;
use std::{fs, path::Path};

pub fn build(out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=assets");
    for folder in ["", "savers", "weather"] {
        let target = out.join(folder);
        fs::create_dir_all(&target)?;
        for entry in fs::read_dir(Path::new("assets").join(folder))? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "svg") {
                continue;
            }
            let source = fs::read(&path)?;
            let sizes: &[Option<u16>] = if folder == "weather" {
                &[Some(48), Some(68), Some(88), Some(90), Some(98), Some(106)]
            } else {
                &[None]
            };
            let mut file = Vec::new();
            for &size in sizes {
                let pixels = svg::render(&source, size, 720)?;
                // Premultiplied white is (a,a,a,a). Only these textures can
                // discard RGB without a rounding error on antialiased edges.
                let mask = pixels.data().chunks_exact(4).all(|p| p == [p[3]; 4]);
                let data = if mask {
                    let alpha: Vec<_> = pixels.pixels().iter().map(|p| p.alpha()).collect();
                    compress_to_vec_zlib(&alpha, 9)
                } else {
                    compress_to_vec_zlib(pixels.data(), 9)
                };
                file.extend((pixels.width() as u16).to_le_bytes());
                file.extend((pixels.height() as u16).to_le_bytes());
                file.push(if mask { 1 } else { 4 });
                file.extend(u32::try_from(data.len())?.to_le_bytes());
                file.extend(data);
            }
            fs::write(target.join(entry.file_name()).with_extension("bin"), file)?;
        }
    }
    Ok(())
}
