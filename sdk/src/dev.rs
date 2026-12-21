//! `lair dev`: opens an add-on project in the simulator shipped next to
//! `lair`. The simulator loads the project again after every save.
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

/// The simulator inside the SDK folder, which holds `lair` in `bin`.
const SIMULATOR: &str = "Local Air Simulator.app/Contents/MacOS/local-air-preview";

/// The simulator to run: `chosen`, the value of `LAIR_SIMULATOR`, or the
/// one in the SDK folder of the `lair` program at `exe`.
pub fn simulator(chosen: Option<OsString>, exe: &Path) -> Result<PathBuf, String> {
    if let Some(path) = chosen.map(PathBuf::from) {
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!("LAIR_SIMULATOR: no program {}", path.display()))
        };
    }
    exe.parent()
        .and_then(Path::parent)
        .map(|sdk| sdk.join(SIMULATOR))
        .filter(|path| path.is_file())
        .ok_or_else(|| {
            "no simulator next to lair. Run lair from the SDK folder that make sdk \
             builds, or set LAIR_SIMULATOR to the simulator program"
                .into()
        })
}

/// Run the simulator with the project in `dir` until its window closes.
/// A project with problems opens too: the simulator reports them and waits
/// for the fix.
pub fn run(simulator: &Path, dir: &Path) -> Result<bool, String> {
    let dir = dir
        .canonicalize()
        .ok()
        .filter(|dir| dir.is_dir())
        .ok_or_else(|| format!("no folder {}", dir.display()))?;
    Command::new(simulator)
        .arg("--addon")
        .arg(dir)
        .status()
        .map(|status| status.success())
        .map_err(|e| format!("{}: {e}", simulator.display()))
}
