use std::{env, fs, path::PathBuf, process::Command};

#[path = "src/ui/savers/eyes/font.rs"]
mod clock_font;

#[cfg(feature = "packed-art")]
#[path = "src/ui/icons/pack.rs"]
mod pack;

#[cfg(feature = "packed-tzdb")]
#[path = "src/app/tzdb/pack.rs"]
mod pack_zones;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    clock_font::build(&PathBuf::from(env::var_os("OUT_DIR").unwrap()))?;
    #[cfg(feature = "packed-art")]
    pack::build(&PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("art"))?;
    #[cfg(feature = "packed-tzdb")]
    pack_zones::build(&PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("zones"))?;
    // Separate Cargo targets may build concurrently. Each gets its own dist.
    let dist = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("dist");
    println!("cargo:rerun-if-env-changed=CGS_WEB_PREBUILT");
    if env::var("CGS_WEB_PREBUILT").as_deref() == Ok("1") {
        fs::create_dir_all(&dist)?;
        for name in ["index.html", "app.js", "style.css"] {
            println!("cargo:rerun-if-changed=dist/{name}");
            fs::copy(PathBuf::from("dist").join(name), dist.join(name))?;
        }
    } else {
        for path in [
            "web",
            "assets/savers",
            "assets/weather",
            "../site/content/public/favicon.svg",
            "vite.config.ts",
            "tsconfig.json",
            "package.json",
            "package-lock.json",
        ] {
            println!("cargo:rerun-if-changed={path}");
        }
        let status = Command::new("npm")
            .args(["run", "--silent", "build", "--", "--outDir"])
            .arg(&dist)
            .status()?;
        assert!(
            status.success(),
            "Vite build failed. Run npm ci in panel first."
        );
    }
    #[cfg(feature = "web-gzip")]
    for name in ["index.html", "app.js", "style.css"] {
        use flate2::{write::GzEncoder, Compression};
        let mut input = fs::File::open(dist.join(name))?;
        let output = fs::File::create(dist.join(format!("{name}.gz")))?;
        let mut encoder = GzEncoder::new(output, Compression::best());
        std::io::copy(&mut input, &mut encoder)?;
        encoder.finish()?;
    }
    Ok(())
}
