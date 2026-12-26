# Installing Local Air on the Qingping CGS1 over USB

This is a preview build for CGS1 with factory version 4.1.8_0287 and either a Senseair S8 or a Sensirion SCD30 CO₂ sensor. Enable [Adbd Debugging](https://dremchee.github.io/local-air/install#stock-debug) on the monitor. The installer checks permissions before writing. Two pairs of checksums for the factory files have been verified, one for the original files and one with a previously installed dashboard. Installation on a clean physical CGS1 and rollback from it still need testing.

**Early CGS1 boards** use the experimental SCD30 profile. The published 0.2.5 package supports S8 only. With a package that supports SCD30, the [wizard](https://dremchee.github.io/local-air/setup) checks the factory selector and driver files over USB and flags early boards before the trial. The early profile requires SHT3x and SGPC10. Local Air enables PM2.5 control after checking the [board wiring](HARDWARE.md#early-cgs1-with-sensirion-scd30). Manual CO₂ calibration requires the factory calibration attributes. The early profile still needs testing on a physical monitor.

The installer changes how the app starts in `/data/etc/init.d/start.sh`. The kernel, bootloader, partition table, and SnowApp executable stay in place. For a running Local Air installation with OTA enabled, follow the [update instructions](docs/OTA.md#owner-steps). The `install` command does not replace a running version.

**Leave SnowApp and the stock fonts on the device.** During normal operation of our firmware, the SnowApp process does not run. On startup, the [panel](panel/src/ui/resources.rs) built with `device-assets` loads the text font from `/usr/lib/fonts/Roboto-Regular.ttf`. For digits it loads the verified DIN Condensed font from `/data/lib/DNC57.OTF`, falling back to Roboto. The panel includes its own artwork, rendered from SVGs at build time. SnowApp is needed for emergency recovery. The `rollback` command restores only the startup script of the version that was in place before installation, including the dashboard variant.

## Install from the browser

Open [USB installation](https://dremchee.github.io/local-air/install#browser) over HTTPS in desktop Chrome or Edge. Use a data cable and keep the monitor charging at 50% or above. The browser loads the signed plan and retrieves the CGS1 files automatically. It needs direct access to the USB interface. Windows may require WinUSB configuration and Linux may require a permission rule.

The wizard automatically saves the original startup script on the monitor. You can also download `cgs1-start-….sh` for [USB recovery](#usb-rollback). This download is optional. If you save a copy, keep its original name and never run it.

Leave the tab open through the transfer and restart request. Keep power connected. After setup, check touch and fresh readings on the CGS1. Tap **Installation → Install** on its home screen. Wait for **Installation complete** and tap **Done**. No USB reconnection is needed. A restart before confirmation restores the previous interface. Older signed packages without the LCD action still require confirmation in the browser. If USB drops during transfer, check the state in the wizard before retrying.

**Returning to Qingping** from Settings → About → Diagnostics removes Local Air, including its settings, history and OTA files. Back up your data first. Use external power with at least 50% battery. The monitor restores the verified startup script and clears the profile. It waits up to 60 seconds for SnowApp to start before removing the installation directory. If it cannot verify the hand-off, the program files stay on the monitor.

Returning to Qingping from **Installation** preserves Local Air settings and history. Earlier signed packages with a browser return action clear these data after explicit confirmation.

## How startup is protected

No additional Linux packages are needed on the CGS1. Both installers check the SnowApp and startup script combination, stage the files in RAM and verify the installed bundle. The installer stores the original script in `/data/.local-air/appliance/original`. It builds [the launcher](station/scripts/appliance/appliance-start.sh.in) with a copy of the original startup code. Once the history database is ready, it atomically replaces `/data/etc/init.d/start.sh` with a hard link to that launcher.

At boot, the launcher first restores the original startup script, then checks the manifest and files. During a trial, the next boot stays on the previous interface. With automatic startup enabled, the [guard](station/scripts/appliance/appliance-guard.sh) schedules Local Air again only after both counters advance and the display acknowledges cycle 20 or later. A restart during this check can return the device to the previous interface. A startup backup cannot repair damaged storage or replace missing SnowApp files.

## Optional command-line installation and recovery

The following steps use the maintenance utility. Use them for an unsupported browser, permanent rollback or OTA provisioning.

### What you need

- A [Qingping Air Monitor CGS1](HARDWARE.md) with compatible hardware. For the first installation, check free space in `/data` and `/tmp` with `./local-air check`.
- A computer with the `adb` utility in PATH and the `local-air` file for your OS and architecture. Building from source is described below.
- One CGS1 connected over USB with a data-capable cable. The device must be charging or fully charged. The minimum charge is 50%.

## Trial run

Open a terminal in the installer directory. If you unpacked the prebuilt ZIP for Mac, run `shasum -a 256 -c SHA256SUMS`. Make sure each file shows `OK`. This check detects file corruption during transfer. Then review the versions and check compatibility.

```sh
./local-air info
./local-air check
```

The `info` command works without the device. The `check` command reads information over USB. If the version is unknown, space is insufficient, or a modified launch is already scheduled, installation will stop.

```sh
./local-air install
```

The installer compares the original launch file with the copy on the computer. If there is no copy yet, it creates one. On first installation, the programs are transferred to the device's RAM. The installer verifies checksums before and after copying to flash memory, prepares SQLite, and schedules one trial launch. Wait for the `Trial armed` message, then restart the CGS1 normally. The installer does not reboot the device itself.

Check the readings, the display's response to touch, and whether charts open. During the trial, the next boot restores the original interface. To make the launch permanent while the trial version is running, run the commands below.

```sh
./local-air status
```

Wait for `session=ready`, `next=stock` and `keep=no` during the trial. If readings or touch fail, leave the trial unconfirmed. Otherwise run the following commands.

```sh
./local-air keep
./local-air status
```

Use the same `local-air` file for `install` and `keep`. If you rebuild from a different directory, the program checksums may change.

The `keep` command checks that the panel and collector are running, verifies the history and compares the files. If the check fails, save the command output. If the clock is unavailable, restore the date on the device first.

### Verify automatic startup

Before provisioning OTA, check `./local-air status` on the next normal restart. During `session=starting`, `keep=yes` with `next=stock` is expected. Wait and check again without restarting. Look for `session=ready`, `keep=yes` and `next=appliance`, then confirm `cycle` and `displayed` advance. If the previous interface returns unexpectedly or the startup is unknown, save the status output and stop. Leave the startup files intact.

## Wi-Fi updates

For preview builds with OTA support, the optional `./local-air ota-enable release.pub` command is available after `keep`. Use only a verified public key and keep the USB backup of the stock startup script. The preparation steps, on-display confirmation, and limitations are described in the [OTA guide](docs/OTA.md). Regular installation works without this command.

## Repair Local Air over USB without SnowApp

The maintenance CLI in this checkout can save and repair the **confirmed OTA version**. This requires a CGS1 with a supported Local Air OTA manager, working Linux, writable `/data` and USB ADB. Keep the factory files in place. Initial installation, stock rollback and uninstall still need them.

To build just the maintenance commands from source, run `cargo build --locked -p cgs1-appliance --bin local-air` and use `target/debug/local-air` in place of `./local-air`. This build does not embed ARM programs.

After the display and readings work and `./local-air status` reports `session=ready` and `next=ota`, run

```sh
./local-air recovery-save
```

Repeat after each confirmed update. The computer saves the two programs and their guard in a private `recovery-<manifest digest>` directory under `~/Qingping Backups/CGS1-…/`. This reads the monitor without writing to it. Save settings and history separately. The startup backup from the browser cannot replace this copy.

If the confirmed pair fails to start, check `./local-air status`. The updated dispatcher reports `session=recovery` when the factory app or its watchdog is missing. The screen may stay blank. With factory fallback, including on earlier supported dispatchers, the session can report `returned`. The new dispatcher takes effect on installation or [USB startup refresh](docs/OTA.md), separately from Wi-Fi updates.

With the same monitor connected to the computer, external power and at least 50% charge, run

```sh
./local-air recovery-restore
```

After success, restart normally and check `./local-air status` and fresh readings. If USB drops, reconnect and check status. Retry the command if the monitor is still in recovery or fallback. A successful repair only changes the next boot. It leaves the running session alone.

The CLI requires intact startup scripts, key, original startup copies, launcher, `keep` and OTA active digest. It refuses a pending OTA transaction or a different release. It can replace missing or damaged programs, guard and manifest and re-enable a disabled pair. It cannot repair the Linux filesystem, fix a bug in that version or restore a lost OTA journal.

## Back up the startup script in your browser

When transferring a copy downloaded via WebUSB, connect the corresponding CGS1. Run `./local-air import-backup PATH_TO_FILE`. Keep the original name `cgs1-start-<SHA-256 of serial number>.sh`. The installer compares the contents with the known original launch for this SnowApp variant and saves a copy on the computer. A matching copy stays unchanged. The import itself does not change the device's launch. To save a copy before installation without a browser, use `./local-air backup`.

## USB rollback

Connect the same CGS1 to the computer with its verified backup. If you only have a browser download, [import the backup](#back-up-the-startup-script-in-your-browser) first. If you skipped the download, run `./local-air backup` to retrieve the original while it is still available on the monitor. Once the backup is verified, run

```sh
./local-air rollback
./local-air status
```

The installer verifies the backup, restores the original script and asks the running session to stop. Confirm `next=stock` and `keep=no`. If the display has not changed yet, restart normally after verification. A previous dashboard startup script still needs its dashboard files to work.

Programs, settings and history remain on the device. After rollback and restart, the CLI can schedule another trial or replace the programs. During replacement it moves the old programs to `/data/.local-air/.usb-previous` and removes the verified old set after publishing the new one. If power fails, check startup and data integrity before attempting another install.

## If the USB connection drops

Reconnect the cable and run `./local-air status` before restarting. The last command may have completed on the device even if the computer did not receive a response. Compare `next-panel` and `next-station`, if present, with the output of `./local-air info`.

| When the connection dropped | What `status` shows | What to do |
| --- | --- | --- |
| During `install` | `next=stock`, `keep=no`, `session=inactive` | Repeat `check`, then `install` with the same installer. It will recheck the already written set |
| After `install` | `next=appliance`, `keep=no`, both versions match | The trial is already scheduled. You can restart the device normally |
| During `keep` | `next=stock`, `keep=no`, `session=ready` | Repeat `keep` with the same installer |
| After `keep` | `next=appliance`, `keep=yes`, both versions match | Automatic startup is already enabled |
| During `rollback` | The rollback response was lost | Repeat `rollback` from the same computer and make sure that `next=stock` and `keep=no` |

If the first installation was interrupted while creating SQLite and the launch remained stock, repeat `check` and `install` with the same file. The installer will finish creating the empty database or writing the sensor profile. When reinstalling over an existing database, readings and saved corrections stay in place. If the database already contains measurements without a profile, or the profile belongs to a different board, installation will stop before the launch is changed.

If you get a different result or the versions do not match, save the output and stop. Do not delete files manually. Leftovers from an interrupted transfer in `/tmp` will disappear on reboot. The next `install` removes unfinished copies on flash memory and the inactive update files before it counts free space, and `check` already counts them as free. If the device lost power while writing to flash memory, check its state and data integrity first.

## Data retention

- On the computer, `~/Qingping Backups/CGS1-<SHA-256 of USB serial number>/start.sh` stores the original contents of the only file that gets replaced. This is the copy used to restore the launch. It does not include a full NAND image, network profiles, or sensor readings. An existing copy is verified and not overwritten. The `./local-air backup` command separately creates or verifies the copy. When moving to another computer, preserve the directory and its permissions.
- A short `original` script remains on the device for emergency startup without a computer. The installer does not create archives of old versions on flash memory.
- Before checking files, the app loader restores the stock script. If the launch succeeded and permanent mode is enabled, our version is scheduled again after the collector and display are confirmed to work. On failure, an automatic return to SnowApp is possible.

## Building from source

On a Mac, you need Rust via rustup, Zig 0.14.1 in PATH or in the `ZIG` variable, and Make. Unpack the source archive and run from the project root

```sh
rustup target add armv7-unknown-linux-musleabihf armv7-unknown-linux-gnueabihf
make installer
cd tools/target/release
./local-air info
```

The display uses the CGS1 system glibc and loads `/usr/lib/libMali.so` for Mali-400 acceleration after the boot screen. A failed first frame cannot confirm a trial. If rendering stops later, the LCD can show stale readings. Check System → Diagnostics in the web panel before running `keep`. The sensor collector uses musl and runs independently.

The desktop installer `target/release/local-air` embeds both ARM programs. A new USB installation writes `/data/.local-air/appliance/air-service` and `/data/.local-air/appliance/air-display`. Running it requires a system shell and ADB. In a build with `device-assets`, the panel loads the system Roboto font from the CGS1. The original startup script is read over USB from the specific device. The `backups`, `station/recordings`, and `panel/private` folders are not required for this build. Do not include them in a release.


## Third-Party components

Local Air itself is licensed under GPL-3.0-or-later, and every archive includes its `LICENSE`. The shared libraries in `platform/`, `core/`, `services/`, `interface/` and `crates/` are available under MIT OR Apache-2.0.

Both archives include `RUST-DEPENDENCIES.tsv` with versions and licenses of regular Cargo dependencies, and `THIRD-PARTY-NOTICES.txt` with license texts and sources, including Vue and Vue Router. The prebuilt ZIP also contains the Rust standard library notices in `COPYRIGHT-library.html`. The metadata for `drm-fourcc 2.2.0` lists MIT. The release has no license file, so the notices use the text the project added later.

`THIRD-PARTY-NOTICES.txt` also lists the sources for coordinates, city search results, and weather. Terms depend on the selected service. [Open-Meteo](https://open-meteo.com/en/docs/geocoding-api) uses [GeoNames](https://www.geonames.org/export/) for search. For air quality data, [Open-Meteo cites CAMS ENSEMBLE](https://open-meteo.com/en/docs/air-quality-api). [OpenWeather](https://openweathermap.org/guide) terms depend on the subscription. Before distribution, separately verify the right to include the logo in the build.
