//! Local preview and capture utilities. Never write to the CGS1.
mod assets;
mod gallery;
use anyhow::{bail, ensure, Result};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [cmd] if cmd=="assets"=>assets::extract(&root().join("panel/private")),
        [cmd] if cmd=="preview-resets"=>gallery::resets(),
        [cmd,a,b,out] if cmd=="compare-screen"=>gallery::compare(Path::new(a),Path::new(b),Path::new(out)),
        [cmd,path,mode] if cmd=="compare-arm"=>compare_arm(Path::new(path),mode),
        _=>bail!("usage: assets | preview-resets | compare-screen QT_DIR ARM_DIR OUTPUT.html | compare-arm DIR MODE")
    }
}
fn rgb(path: &Path) -> Result<Vec<u8>> {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .output()?;
    ensure!(
        out.status.success() && out.stdout.len() == 720 * 720 * 3,
        "failed to read {}",
        path.display()
    );
    Ok(out.stdout)
}

fn compare_arm(dir: &Path, mode: &str) -> Result<()> {
    ensure!(
        matches!(mode, "" | "--guide" | "--history" | "--segments"),
        "unknown mode {mode}"
    );
    let mac = dir.join("mac");
    let mut images = Vec::<PathBuf>::new();
    for f in fs::read_dir(&mac)? {
        let path = f?.path();
        if path.extension().is_some_and(|s| s == "png") {
            images.push(path.strip_prefix(&mac)?.into());
        }
    }
    ensure!(images.len() == 8, "missing preview");
    if mode == "--guide" {
        images.push("guide/offline.png".into());
        images.push("guide/wifi-saved.png".into());
        images.push("guide/location-saved.png".into());
        for i in 0..9 {
            for page in ["language", "wifi", "location"] {
                images.push(format!("guide/{page}-{i}.png").into());
            }
        }
    }
    if mode == "--segments" {
        for name in [
            "screen/Adapter",
            "screen/Battery",
            "mqtt/host",
            "mqtt/password",
            "system/OffsetKeyboard",
            "system/OffsetAdd",
            "system/OffsetSubtract",
            "system/OffsetAddPercent",
            "system/OffsetSubtractPercent",
        ] {
            images.push(format!("{name}.png").into());
        }
    }
    if matches!(mode, "--history" | "--segments") {
        let mut keys = vec!["co2", "pm25", "temperature", "humidity", "tvoc"];
        for name in ["state.json", "24h.json", "30d.json"] {
            if serde_json::from_slice::<serde_json::Value>(&fs::read(dir.join(name))?)?
                .get("indices")
                .is_some()
            {
                keys.extend(["poa", "pmv"]);
                break;
            }
        }
        images.push("history/pm25-alt-standard.png".into());
        for key in keys {
            for period in ["24h", "30d", "legend"] {
                images.push(format!("history/{key}-{period}.png").into());
            }
        }
    }
    for file in &images {
        let a = mac.join(file);
        let b = dir.join("arm").join(file);
        if fs::read(&a)? == fs::read(&b)? {
            continue;
        }
        let mut count = 0;
        let mut max = 0;
        for (x, y) in rgb(&a)?.into_iter().zip(rgb(&b)?) {
            if x != y {
                count += 1;
                max = max.max(x.abs_diff(y));
            }
        }
        println!(
            "{} different channels {count} max delta {max}",
            file.display()
        );
        ensure!(count <= 100 && max <= 2, "frame mismatch");
    }
    println!("PASS {} previews", images.len());
    Ok(())
}
