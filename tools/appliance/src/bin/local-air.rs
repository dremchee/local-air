#![forbid(unsafe_code)]
use anyhow::{bail, Result};

fn takes_path(action: &str) -> bool {
    matches!(action, "ota-enable" | "ota-refresh" | "import-backup")
}

fn main() -> Result<()> {
    rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o077));
    let args: Vec<_> = std::env::args().skip(1).collect();
    let action = match args.as_slice() {
        [] => "--help",
        [a] if !takes_path(a) => a.as_str(),
        [a, _] if takes_path(a) => a.as_str(),
        _ => bail!("expected a single command, see local-air --help"),
    };
    if matches!(action, "--help" | "-h") {
        println!(
            "Local Air for Qingping CGS1 · USB (ADB) · 4.1.8_0287
  info      Show packaged versions offline
  check     Check USB, compatibility and free space without writing
  backup    Save or verify the original startup on this computer
  import-backup PATH   Verify a browser startup download against USB and save locally
  install   Save the original startup on this computer and arm one trial boot
  keep      Verify the running trial and enable automatic startup
  ota-enable PUBLIC   Enable signed OTA after keep using a raw Ed25519 public key
  ota-refresh PUBLIC  Replace the startup scripts of an installation with OTA
  ota-undo  Put back the startup scripts saved by ota-refresh
  recovery-save  Save the confirmed OTA programs on this computer
  recovery-restore  Repair the same confirmed programs after a failed boot
  rollback  Restore startup from this computer. History and settings are kept
  status    Show running and next versions

No command reboots the device. Keep the backup under ~/Qingping Backups."
        );
        return Ok(());
    }
    #[cfg(usb_images)]
    let images = Some((
        include_bytes!(env!("CGS1_STATION")).as_slice(),
        include_bytes!(env!("CGS1_DISPLAY")).as_slice(),
    ));
    #[cfg(not(usb_images))]
    let images = None;
    let result = cgs1_appliance::usb::run(action, images, args.get(1).map(std::path::Path::new));
    if result.is_err()
        && matches!(
            action,
            "install" | "keep" | "rollback" | "ota-enable" | "ota-refresh" | "ota-undo"
        )
    {
        eprintln!("If USB was interrupted, reconnect and run local-air status before restarting. See INSTALL.md.");
    }
    result
}
