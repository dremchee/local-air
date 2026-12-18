//! Paths on the CGS1, compiled from the same layout as the boot scripts.
#![forbid(unsafe_code)]
mod stages;
pub mod vendor;
pub use stages::{PAIR_STAGE, PANEL_STAGE};
include!(concat!(env!("OUT_DIR"), "/paths.rs"));

/// Render only the named substitutions. Unknown variables must never reach the device.
pub fn render(mut text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    while let Some((before, token)) = text.split_once("@CGS_") {
        let (key, rest) = token
            .split_once('@')
            .expect("unterminated device path in template");
        let (_, path) = PATHS
            .iter()
            .find(|(name, _)| *name == key)
            .expect("unknown device path in template");
        result.push_str(before);
        result.push_str(path);
        text = rest;
    }
    result.push_str(text);
    result
}

/// Signed-off releases without a marker remain usable for rollback.
pub fn check_layout(mut binary: &[u8]) -> Result<(), String> {
    const PREFIX: &[u8] = b"CGS1_LAYOUT=";
    while let Some(i) = binary.iter().position(|&byte| byte == PREFIX[0]) {
        let candidate = &binary[i..];
        if candidate.starts_with(PREFIX) && !candidate.starts_with(LAYOUT.as_bytes()) {
            return Err(
                "ARM binary and device.toml have different paths, rebuild both programs".into(),
            );
        }
        binary = &candidate[1..];
    }
    Ok(())
}
