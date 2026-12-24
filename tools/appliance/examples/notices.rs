//! Collect upstream notices on the packaging host. Never embed local Cargo paths.
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::{collections::BTreeMap, env, fs, path::Path};

type Notices = BTreeMap<String, Vec<String>>;

fn add(texts: &mut Notices, label: String, file: &Path) -> Result<()> {
    ensure!(
        file.symlink_metadata()?.is_file(),
        "unexpected file {label}"
    );
    let text = fs::read_to_string(file).with_context(|| label.clone())?;
    ensure!(!text.trim().is_empty(), "empty notice {label}");
    texts.entry(text).or_default().push(label);
    Ok(())
}

fn collect(texts: &mut Notices, label: &str, dir: &Path) -> Result<usize> {
    let mut count = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().context("invalid filename")?;
        if [
            "LICENSE",
            "UNLICENSE",
            "COPYING",
            "COPYRIGHT",
            "NOTICE",
            "AUTHORS",
        ]
        .iter()
        .any(|prefix| name.to_ascii_uppercase().starts_with(prefix))
            && entry.file_type()?.is_file()
        {
            add(texts, format!("{label} / {name}"), &entry.path())?;
            count += 1;
        }
    }
    Ok(count)
}

// Some workspace releases omit the repository-level license files.
// Match the exact upstream commit from the published crate before using them.
fn upstream(name: &str, revision: &str) -> Result<&'static str> {
    match (name, revision) {
        ("accesskit", "a55d3e1a18bb9ef0e4bccc9083fb13c3e0ad8969") => Ok("AccessKit/accesskit"),
        ("constify", "d17cbcdb2bf4e853543c4c7db61c9d4e2f2233a4") => {
            Ok("DGriffin91/egui_software_backend")
        }
        // Upstream added its license text after this release (bb1b81f).
        ("drm-fourcc", "7b9f80060ffd4b35cd236437e65a17fb517d163c") => {
            Ok("dzfranklin/drm-fourcc-rs")
        }
        ("ecolor" | "egui" | "emath" | "epaint", "65cb282a198d2dd72b6ca2346cc73eba45b7a830") => {
            Ok("emilk/egui")
        }
        // Release 0.2.0 declares MIT without its text. The repository has none.
        ("dispatch", "82d6c7a5b75dc0c71c3f46f87bb6c16a476f7748") => Ok("SSheldon/rust-dispatch"),
        (
            "block2"
            | "objc-sys"
            | "objc2"
            | "objc2-app-kit"
            | "objc2-core-foundation"
            | "objc2-core-graphics"
            | "objc2-encode"
            | "objc2-foundation"
            | "objc2-quartz-core",
            "4fc083f1c6d6784577e38b0ee8dbd344481e2fd2"
            | "5237cbf081d04ef75a1f6a207b4018e7c1ae7438"
            | "7b1abfd750a2cacaea71d6a56ecfb83cb7de560b"
            | "8d214f5477365ffcbcbb7de058c86ed9a518efb7"
            | "d7d2fa23ceaa5e6096c923b081040e5d81b3b9df"
            | "e282618be4c3a3b9542957e0c8540e9588472ce8",
        ) => Ok("madsmtm/objc2"),
        ("profiling", "8271551172eb6fa4cba47369aedd93790c623df9") => Ok("aclysma/profiling"),
        ("qrcodegen", "720f62bddb7226106071d4728c292cb1df519ceb") => Ok("nayuki/QR-Code-generator"),
        ("rumqttc", "f1e9e8d558783f942993046679cdf3c8c3a3d36b") => Ok("bytebeamio/rumqtt"),
        _ => bail!("review missing notices for {name} at {revision}"),
    }
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let inventory = fs::read_to_string(args.next().context("expected inventory")?)?;
    let mut roots = BTreeMap::new();
    for file in args {
        let metadata: Value = serde_json::from_slice(&fs::read(file)?)?;
        for p in metadata["packages"]
            .as_array()
            .context("expected packages")?
        {
            if p["source"].is_null() {
                continue;
            }
            let key = format!(
                "{}\tv{}",
                p["name"].as_str().unwrap(),
                p["version"].as_str().unwrap()
            );
            let manifest = Path::new(p["manifest_path"].as_str().unwrap());
            let dir = manifest.parent().unwrap().to_owned();
            if let Some(other) = roots.insert(key.clone(), dir.clone()) {
                ensure!(other == dir, "ambiguous Cargo source for {key}");
            }
        }
    }
    let mut texts = Notices::new();
    let extra = Path::new("tools/notices");
    add(
        &mut texts,
        "Vue Router 4.6.5".into(),
        &extra.join("vue-router/LICENSE"),
    )?;
    add(&mut texts, "Vue 3.5.48".into(), &extra.join("vue/LICENSE"))?;
    add(
        &mut texts,
        "Lucide 1.94.0".into(),
        &extra.join("lucide/LICENSE"),
    )?;
    add(&mut texts, "musl".into(), &extra.join("musl-COPYRIGHT"))?;
    add(
        &mut texts,
        "D-DIN Condensed font, Datto".into(),
        Path::new("panel/assets/fonts/D-DIN-OFL.txt"),
    )?;
    let mut lines = inventory.lines();
    ensure!(
        lines.next() == Some("crate\tversion\tdeclared_license"),
        "unexpected header"
    );
    for line in lines {
        let (key, _) = line.rsplit_once('\t').context("bad inventory")?;
        let (name, version) = key.split_once('\t').context("missing version")?;
        let dir = roots
            .get(key)
            .with_context(|| format!("missing metadata for {key}"))?;
        let label = format!("{name} {version}");
        if collect(&mut texts, &label, dir)? == 0 {
            let vcs: Value = serde_json::from_slice(&fs::read(dir.join(".cargo_vcs_info.json"))?)?;
            let rev = vcs["git"]["sha1"].as_str().context("missing revision")?;
            let repo = upstream(name, rev)?;
            let source = format!("{label} / https://github.com/{repo}/tree/{rev}");
            let files = extra.join(repo.split_once('/').unwrap().1);
            ensure!(
                collect(&mut texts, &source, &files)? > 0,
                "missing files for {label}"
            );
        }
        if name == "ring" {
            for subdir in ["third_party/fiat", "src/polyfill/once_cell"] {
                ensure!(
                    collect(
                        &mut texts,
                        &format!("{label} / {subdir}"),
                        &dir.join(subdir)
                    )? > 0,
                    "missing {subdir}"
                );
            }
        }
    }
    println!("{}", fs::read_to_string(extra.join("intro.txt"))?);
    for (text, mut labels) in texts {
        labels.sort();
        println!(
            "---------------------------------------------------------------------\n{}\n\n{text}\n",
            labels.join("\n")
        );
    }
    Ok(())
}
