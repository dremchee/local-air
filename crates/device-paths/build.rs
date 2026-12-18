mod layout;
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-env-changed=CGS1_DEVICE_CONFIG");
    println!("cargo:rerun-if-changed=layout.rs");
    println!("cargo:rerun-if-changed=src/stages.rs");
    let source = match env::var_os("CGS1_DEVICE_CONFIG").map(PathBuf::from) {
        Some(path) if !path.is_absolute() => {
            return Err("CGS1_DEVICE_CONFIG must be absolute".into())
        }
        Some(path) => path,
        None => PathBuf::from("../../device.toml"),
    };
    println!("cargo:rerun-if-changed={}", source.display());
    let layout = layout::parse(&fs::read_to_string(&source)?)?;
    let mut code = format!("pub const LAYOUT: &str = {:?};\n", layout.marker());
    for (name, path) in &layout.0 {
        code.push_str(&format!("pub const {name}: &str = {path:?};\n"));
    }
    code.push_str("pub const PATHS: &[(&str,&str)] = &[\n");
    for (name, _) in &layout.0 {
        code.push_str(&format!("({name:?}, {name}),\n"));
    }
    code.push_str("];\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("paths.rs"),
        code,
    )?;
    Ok(())
}
