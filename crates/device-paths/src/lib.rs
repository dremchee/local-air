//! Paths on the CGS1, compiled from the same layout as the boot scripts.
#![forbid(unsafe_code)]
pub mod vendor;
include!(concat!(env!("OUT_DIR"), "/paths.rs"));

/// Update directories whose switch can own the next boot of a running appliance.
pub const PANEL_STAGE: &str = "panel-b";
pub const PAIR_STAGE: &str = "pair-b";

/// Render only the named substitutions. Unknown variables must never reach the device.
pub fn render(text: &str) -> String {
    let mut result = text.to_owned();
    for &(key, path) in PATHS {
        result = result.replace(&format!("@CGS_{key}@"), path);
    }
    assert!(!result.contains("@CGS_"), "unknown device path in template");
    result
}

/// Signed-off releases without a marker remain usable for rollback.
pub fn check_layout(binary: &[u8]) -> Result<(), String> {
    let has = |text: &str| binary.windows(text.len()).any(|w| w == text.as_bytes());
    if has("CGS1_LAYOUT=") && !has(LAYOUT) {
        return Err(
            "ARM binary and device.toml have different paths, rebuild both programs".into(),
        );
    }
    Ok(())
}
