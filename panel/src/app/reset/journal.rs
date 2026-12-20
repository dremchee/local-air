//! A confirmed reset is replayable without storing any original credentials.
//! Fixed-size payload, no filenames or arbitrary preference data from the disk.
use super::*;
use device_paths::RESET_MARKER;
use ring::digest;

const MAGIC: &[u8; 8] = b"LAIRRST1";

fn encode(prefs: &Preferences) -> [u8; 64] {
    let mut bytes = [0; 64];
    bytes[..8].copy_from_slice(MAGIC);
    bytes[8..16].copy_from_slice(&prefs.pm25_run.to_le_bytes());
    bytes[16..24].copy_from_slice(&prefs.co2_calibration_run.to_le_bytes());
    bytes[24..32].copy_from_slice(&prefs.tvoc_reset_run.to_le_bytes());
    let checksum = digest::digest(&digest::SHA256, &bytes[..32]);
    bytes[32..].copy_from_slice(checksum.as_ref());
    bytes
}

pub(super) fn read(dir: &Path) -> Result<Option<Preferences>> {
    let path = dir.join(RESET_MARKER);
    let Some(bytes) = snapshot(&path)? else {
        return Ok(None);
    };
    if bytes.len() != 64
        || &bytes[..8] != MAGIC
        || digest::digest(&digest::SHA256, &bytes[..32]).as_ref() != &bytes[32..]
    {
        return Err("invalid reset marker".into());
    }
    let mut prefs = Preferences::default();
    prefs.setup_pending = true;
    prefs.pm25_run = u64::from_le_bytes(bytes[8..16].try_into()?);
    prefs.co2_calibration_run = u64::from_le_bytes(bytes[16..24].try_into()?);
    prefs.tvoc_reset_run = u64::from_le_bytes(bytes[24..32].try_into()?);
    Ok(Some(prefs))
}

/// The station holds wifi.lock through publication, every mutation and removal.
pub(super) fn publish(dir: &Path, prefs: &Preferences) -> Result<()> {
    let path = dir.join(RESET_MARKER);
    if read(dir)?.is_some() {
        return Err("previous reset still pending".into());
    }
    replace(&path, Some(&encode(prefs)))?;
    sync_parent(&path)?;
    #[cfg(test)]
    tests::power::checkpoint("published");
    Ok(())
}

// Even if unlink succeeded, a failed directory sync leaves the outcome
// uncertain. The running panel must not accept another settings change.
#[derive(Debug)]
pub(super) struct FinishError(io::Error);

impl std::fmt::Display for FinishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot finalize settings reset: {}", self.0)
    }
}

impl std::error::Error for FinishError {}

pub(super) fn finish(dir: &Path) -> Result<()> {
    let path = dir.join(RESET_MARKER);
    fs::remove_file(&path)
        .and_then(|_| sync_parent(&path))
        .map_err(FinishError)?;
    #[cfg(test)]
    tests::power::checkpoint("finished");
    Ok(())
}
