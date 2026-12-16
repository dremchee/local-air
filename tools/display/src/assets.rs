//! Restore the selected Qt resources from the owner's local backup.
use anyhow::Result;
use std::{fs, os::unix::fs::DirBuilderExt, path::Path};
pub fn extract(dir: &Path) -> Result<()> {
    let backups = crate::root().join("backups");
    let icons = device_assets::icons(&backups.join("2026-12-14_00-47-49/SnowApp"))?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    for (name, bytes) in icons {
        fs::write(dir.join(name), bytes)?;
    }
    let fonts = backups.join("2026-12-15-before-cmf");
    fs::copy(
        fonts.join("fonts/Roboto-Regular.ttf"),
        dir.join("Roboto-Regular.ttf"),
    )?;
    fs::copy(fonts.join("DNC57.OTF"), dir.join("DNC57.otf"))?;
    Ok(())
}
#[test]
fn backup_round_trip() -> Result<()> {
    if !crate::root()
        .join("backups/2026-12-14_00-47-49/SnowApp")
        .exists()
    {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    extract(dir.path())?;
    for f in fs::read_dir(dir.path())? {
        let f = f?;
        let existing = crate::root().join("panel/private").join(f.file_name());
        if existing.exists() {
            anyhow::ensure!(
                fs::read(existing)? == fs::read(f.path())?,
                "asset mismatch {:?}",
                f.file_name()
            );
        }
    }
    Ok(())
}
