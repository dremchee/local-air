//! Paths on the CGS1, compiled from the same layout as the boot scripts.
#![forbid(unsafe_code)]
pub mod session;
mod stages;
pub mod vendor;
pub use stages::{PAIR_STAGE, PANEL_STAGE};
include!(concat!(env!("OUT_DIR"), "/paths.rs"));

/// Durable settings reset intent shared by the supervisor and display.
pub const RESET_MARKER: &str = ".reset-v1";

/// Durable backup restore intent shared by the supervisor and display.
pub const RESTORE_MARKER: &str = ".restore-v1";

/// OTA replaces only the two executables. The installed dispatcher and guard
/// keep their original, fixed filenames until the next USB installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Programs {
    pub service: &'static str,
    pub display: &'static str,
}

impl Programs {
    pub const CURRENT: Self = Self {
        service: "air-service",
        display: "air-display",
    };
    pub const V025: Self = Self {
        service: "local-air",
        display: "air-display",
    };

    pub fn running() -> Self {
        static NAMES: std::sync::OnceLock<Programs> = std::sync::OnceLock::new();
        *NAMES.get_or_init(|| Self::installed_at(std::path::Path::new(BIN)))
    }

    // Both layouts use air-display, including when it runs from a trial slot.
    fn installed_at(root: &std::path::Path) -> Self {
        if !root.join(Self::CURRENT.service).exists() && root.join(Self::V025.service).is_file() {
            Self::V025
        } else {
            Self::CURRENT
        }
    }

    pub fn service_path(self) -> std::path::PathBuf {
        std::path::Path::new(BIN).join(self.service)
    }
}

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

#[test]
fn shared_display_name_does_not_select_the_service() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("air-layout-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    fs::write(root.join("air-display"), []).unwrap();
    fs::write(root.join("local-air"), []).unwrap();
    assert_eq!(Programs::installed_at(&root), Programs::V025);
    fs::rename(root.join("local-air"), root.join("air-service")).unwrap();
    assert_eq!(Programs::installed_at(&root), Programs::CURRENT);
    fs::remove_dir_all(root).unwrap();
}
