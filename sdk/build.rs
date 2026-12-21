//! Embed the browser preview when `make lair` has built it. Without it,
//! `lair dev` explains how to build it and the other commands work as usual.
use std::path::Path;

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets the manifest folder");
    let wasm = Path::new(&dir).join("preview/dist/preview.wasm");
    println!("cargo::rustc-check-cfg=cfg(preview)");
    println!("cargo::rerun-if-changed={}", wasm.display());
    if wasm.is_file() {
        println!("cargo::rustc-cfg=preview");
        println!("cargo::rustc-env=LAIR_PREVIEW_WASM={}", wasm.display());
    }
}
