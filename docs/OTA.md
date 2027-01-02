# Updating Local Air through the web panel

## Scope of the first version

The update covers the `air-service` and `air-display` program pair on a first-generation CGS1 running system 4.1.8_0287. `dist` is already built into the panel. The bootloader, kernel, partitions, OEM programs, and launch manager stay unchanged. The installed launcher determines the filenames. A device provisioned through v0.2.5 keeps `local-air` and `air-display` across Wi-Fi updates. Use the original USB installer for that installation. The manager and the trust key are installed separately over USB. The owner uploads a local file or enables the daily [online check](#online-channel).

**Status is preliminary.** Before the first public release, the following are required: testing on a separate CGS1, power interruption during the switchover, and recovery over USB. The presence of the "System" section in the current version does not yet mean that the OTA manager is installed.

## Owner steps

1. Save the [launch backup](../INSTALL.md) and the installer file. First perform a regular installation and trial launch, then confirm it with `keep`.
2. Verify the public key against a trusted source. Use the same installer to run `./local-air ota-enable /path/to/release.pub` and restart the device normally. The browser installer on Pages runs the same opt-in right after keep with the release key pinned in `usb-pin.ts`. The plan carries the generated dispatcher, watch, bootstrap and commit scripts, and a failure there leaves the kept installation without OTA. The development command with pre-verified hashes from `tools/appliance/pins.txt` is `sh tools/run.sh appliance-upgrade ota-enable --public-key /path/to/release.pub`.
3. Charge to at least 50%. It is better to keep the device plugged in. Startup scripts installed over USB before 0.2.14 also require a cable, see [below](#power). Enable web access on a trusted local network. HTTP transmits data without encryption. Avoid public networks and external port forwarding.
4. Download a copy of the settings and history in the "System" section. Select the `.lair` file, upload it, and verify the version and description. The device accepts one maintenance operation at a time.
5. Click "Install update" and confirm the version and release number on the LCD within 45 seconds. If you decline or the time runs out, the verified file remains available for another confirmation. If the charge or, with earlier scripts, the adapter is lost after consent, the pending update continues once the condition is met again.
6. Wait for the device to finish writing history and restart. After the network comes back, log in again and check the status, both versions, and new readings. If the connection drops, read the state first. Do not blindly resubmit the installation.

If the previous version is restored, write down the number of the rejected release. A fixed build must have a higher number. If both versions fail, the device falls back to launching the factory app. Keep the USB installer for [launch recovery](../INSTALL.md#usb-rollback). After a rollback or a new installation, confirm it with `keep` and run `ota-enable` again. While the launcher starts the CGS1, the update manager is not in use, so `ota-enable` clears what the earlier installation left, including the disabled mark and a downloaded release. The number of the last result stays, so older releases are still refused.

## Preparing a release

Run from the project root. The directory with the private key must be outside the repository. Create the key pair only once and store a backup of the private key separately. Only the 32-byte public key is transferred to the device.

```sh
mkdir -m 700 "$HOME/local-air-signing"
cargo run --locked --manifest-path panel/Cargo.toml --features device-assets --example ota -- \
  keygen "$HOME/local-air-signing/release.pk8" "$HOME/local-air-signing/release.pub"
```

Sign the pair locally after `make installer`. In the example, the release number is 17. Each new release gets its own increasing number, including when fixing a failed version.

```sh
cargo run --locked --manifest-path panel/Cargo.toml --features device-assets --example ota -- \
  pack "$HOME/local-air-signing/release.pk8" 17 0.2.0 "Changes in this release" \
  target/armv7-unknown-linux-musleabihf/firmware/air-service \
  target/armv7-unknown-linux-gnueabihf/firmware/air-display \
  local-air-17.lair
```

The tool checks ARM ELF, the program role, path layout, and compatibility markers. Sign only verified pairs with compatible settings and SQLite formats. Rolling back executables does not undo data migrations. Changing formats in a backward-incompatible way requires a separate plan. Changing the manager, key, or launch contract requires USB maintenance.

## USB updates on an installed monitor

The browser recognizes confirmed WebUSB installations by the SHA-256 of their signed release manifest for each supported SnowApp build. The [list](../site/.vitepress/theme/usb-versions.json) covers every release since 0.2.6. `npm run usb-versions` in `site` rebuilds it from the signed headers of the published releases, and the site workflow does so before each build. A Wi-Fi update keeps the guard of the USB installation, so the list has a manifest for each released guard. The release tag determines the target sequence. Pages stages the first 4,172 bytes of the matching online package as `usb/header`. The client verifies the signed header, version, sequence and both images against the signed USB plan.

The commands of this update are in [usb-update.sh](../station/scripts/appliance/usb-update.sh). The release workflow signs them with the release key and puts them into the USB archive as `update.sh` and `update.sig`, next to `plan.json`. A change reaches the site with the next release. Until 0.2.18, the site uses the earlier signed copy in `site/content/public/usb-update`. The browser verifies the entire template before splitting it into legacy ADB commands. The version does not tell which manager and supervisor are installed, because Wi-Fi updates keep them. The browser therefore repeats the read-only check with each pair from [released.json](../station/scripts/appliance/released.json) until one passes. The pinned key must match the new plan. Only the inactive update directory receives the new pair. A pair downloaded over Wi-Fi and not installed is replaced: its signed receipt goes first, so the panel cannot install it in between, and the update can be repeated after an interruption at any step. If power fails during the copy, the panel removes the unfinished `.usb-next` or `incoming` directory on the next start, before the browser can connect again. Publishing `install` last hands control to the existing supervisor for a clean shutdown, trial and rollback. USB confirmation takes place in the browser. The LCD confirmation described below applies to Wi-Fi updates.

## Online channel

The [channel](../panel/src/services/online.rs) is off until the owner enables it in the web panel. The switch is the `online` marker in the OTA directory. About 15 minutes after the display starts and then every 24 hours, `air-display` requests `https://github.com/dremchee/local-air/releases/latest/download/local-air-cgs1.lair`. HTTPS is required for every redirect and the body is limited to the package maximum. **Check now** queues one check regardless of the switch. A failed check is retried after an hour.

Manual and daily checks request only the signed header (up to 4,172 bytes) and keep the offer in memory. Selecting **Download** on the LCD or in the web panel fetches the package and verifies that the complete signed metadata matches the selected release. A changed offer requires another check. Both the download and a manual upload use the same receiver. It rejects trailing bytes and publishes the inactive pair as `ready` only after verification. Installation requires a separate action and confirmation on the LCD.

When a check finds a newer signed release, the LCD home header shows **Update available** in place of the page dots. Swiping still shows the dots. Tap the notice to read the release notes without starting a download. Leaving the offer marks that release as seen until restart. The next release can show a new notice. The notice does not wake the display.

Run `cargo test --locked --offline -p air-display --lib -- home_update_notice check_offer_download_and_review` to check the home header, navigation and notification state with simulated releases.

For a USB installation the launcher may contain several copies of the manifest digest. Only the unique manifest check in `bundle_ok` follows the new pair. The embedded first-boot installer keeps its original bytes and checksum.

[release.sh](../tools/release.sh) bumps the product version, commits, tags and pushes; for example `sh tools/release.sh patch`. [release.yml](../.github/workflows/release.yml) runs all checks on stable tags `vMAJOR.MINOR.PATCH` and then publishes the channel. [ota-release.sh](../tools/ota-release.sh) derives the release number as `MAJOR*1000000 + MINOR*1000 + PATCH` and the notes from the commit subjects since the previous stable tag, cut to fit the header. The private key is the `OTA_SIGNING_KEY` secret of the `release` environment, created once by [ota-keygen.sh](../tools/ota-keygen.sh). A job without the key builds the signer, and the job with the key only runs it, so build scripts of dependencies never see the key. A compromise of the repository or its Actions therefore reaches every device with the channel enabled. Restrict tag pushes and the environment accordingly.

## Format and verification

The [format](../panel/src/services/package.rs) defines the field order. All lengths are in bytes.

| Content | Limit |
| --- | --- |
| ASCII `LAIRPKG1` and JSON length | 8 bytes and u32 big-endian |
| JSON in UTF-8 | Up to 4096 bytes, target, layout, sequence, version, notes, sizes, and SHA-256 of both files |
| Ed25519 signature | 64 bytes over the prefix, length, and raw JSON bytes |
| Collector, then panel | Up to 16 MiB each, uncompressed, without path names or extra data |

The [receiver](../panel/src/services/ota.rs) verifies the signature before writing programs, then reads in blocks of up to 16 KiB. The verified `original`, `appliance-guard.sh`, and `launcher` template are taken from the current installation. The manifest is rebuilt from scratch. 12,544 KiB of free space is reserved, and receiving also requires space for the package, a 256 KiB margin, and 24 free inodes. When re-uploading, account for the copy already stored. On confirmation, the signature, file contents, session, power, and space are checked again. The release number is stored locally and protects against replay through the web interface. Anyone with root access or physical access to the storage is outside this threat model.

## Stages of an update

| Stage | Done by | Durable result | If it stops here |
| --- | --- | --- | --- |
| Check | Panel, header only | None, the offer stays in memory | The next check starts over |
| Download or upload | Panel, after the signature check | `ready` and `signed`, state `ready` | `incoming` is discarded, an earlier `ready` pair stays |
| Confirmation | Owner: **Install and restart** on the LCD, **Allow** on the LCD for a request from the web panel, or the browser over USB | None | A web request expires after 45 seconds |
| Request | Panel, after it checks the signature, both images, session, power and space again | `candidate`, then `install`, state `pending` | Without `install`, the pair stays `ready` |
| Trial | Boot manager | `trial`, state `trial` | The next boot commits or rolls back |
| Outcome | Watcher after a healthy trial, or the manager | `result`, state `installed` or `rollback` | `trial` is removed last, so the outcome is recorded again |

The states are the `Stage` type in the [panel](../panel/src/services/ota.rs) and appear under the same names in the web API. While an update is pending or in trial, another check, upload or installation, a settings reset, and backup export and restore are refused. The release number can be used once, whatever the outcome.

This is a trial of the pair. A [display-only trial](../station/docs/APPLIANCE.md#trial-display-update-without-stopping-sensors) replaces one program without a restart, never touches these files, and turns updates off while it runs.

## Switchover and recovery

The [manager](../station/scripts/appliance/appliance-ota.sh.in) and [supervisor](../station/scripts/appliance/appliance-ota-watch.sh.in) are outside the replaceable pair. For standard paths, the journal is in `/data/.local-air/ota`. Renaming the pair's directories is not allowed in the running system. Markers on disk are published via a temporary file, sync, and rename.

| Last stable state | Action |
| --- | --- |
| Only `incoming` or `ready` | The confirmed pair is loaded. The draft is not executed |
| `install` with a number, `candidate` with a manifest hash | Power, number, current pair, and prepared pair are checked. Before switchover, `install` becomes `trial` |
| `trial`, old pair still in `appliance` | The previous pair is kept on the next launch. The attempt number is consumed |
| `trial`, `appliance` directory missing or containing an unconfirmed version | The pair from `previous`, verified against `active`, is returned to `appliance` |
| `active` already matches `candidate` | `installed` is written, the attempt marker is removed, and the old slot is cleaned up |
| The confirmed pair cannot be launched | After the workers stop, the manager starts the OEM interface if available. The updated manager otherwise waits for [USB repair](#usb-repair-of-the-confirmed-version) |

### Power

`ota_power` in the [common script](../station/scripts/appliance/appliance-ota-common.sh) needs at least 50% charge and a known battery status. The supervisor checks it before the restart and the manager before the switchover. Scripts installed before 0.2.14 also require `Charging` or `Full`. No Wi-Fi update replaces the scripts, so such a device needs a cable for every update until [`ota-refresh`](#replacing-the-startup-scripts) replaces them over USB. The newer supervisor writes `battery` to `/tmp/air-appliance/ota`, and the panel asks for a cable when that word is missing. Restoring the stock firmware and all USB steps still require external power. A restart and an update on battery have not been tested on a device yet.

The supervisor checks that both counters in `pair.health` increase, that the display lags by no more than six cycles, that at least 20 cycles have been displayed, and that a clean shutdown is ready. The trial launch is limited to 120 seconds. On failure, the previous pair takes over without a computer. After confirmation, the previous slot is freed. There is no permanent manual selection of older releases.

The checks are based on [manifest and release sequence in RFC 9124](https://www.rfc-editor.org/rfc/rfc9124.html), [recovery in RFC 9019](https://www.rfc-editor.org/rfc/rfc9019.html), [Ed25519 in RFC 8032](https://www.rfc-editor.org/rfc/rfc8032.html), and [directory sync after writing a file](https://man7.org/linux/man-pages/man2/fsync.2.html). The Local Air format is custom.

## Replacing the startup scripts

`./local-air ota-refresh release.pub` replaces the dispatcher and the supervisor of an installation with OTA. It accepts only scripts from [released.json](../station/scripts/appliance/released.json), which lists every pair shipped with the project key, a healthy running pair, external power and no pending update. The old scripts are saved next to the startup backup on the computer, one folder for each pair, and `./local-air ota-undo` puts back the newest saved pair older than the installed one. A test fails when the scripts or the guard change without an entry in that file. Neither command restarts the device. The new scripts take over at the next start.

The dispatcher pins the checksum of the supervisor, so both cannot change in one step. [The command](../tools/appliance/src/ota.rs) first links the launcher of the confirmed pair as `start.sh`, then renames both scripts and links the new dispatcher. After a power loss in between, the launcher starts the same programs without OTA, and repeating the command finishes the replacement. `cargo test -p cgs1-appliance ota_startup_scripts` cuts the script after each of these steps. The replacement and its undo were also replayed on a copy of the files of a CGS1 running 0.2.13. On a CGS1 running 0.2.15 the command replaced the scripts over USB. After one restart the pair was ready within a minute, `/tmp/air-appliance/ota` contained `battery`, and the settings and every earlier reading were unchanged. `ota-undo` has not been run on a device.

## Updating from 0.2.9

The update code of 0.2.9 accepts a signed package with the current programs and prepares it for the restart. The startup and rollback scripts have not changed since that release. After a rollback, 0.2.9 opens the history and settings of the newer programs and keeps every settings field. This was checked on the host with a throwaway key and copies of the files of a CGS1. The installation over Wi-Fi on a device is part of the release acceptance.

## Backup

The `local-air.cgs1.v1` JSON contains settings for the display, units, language, time display, transitions, the screensaver of an add-on, PM2.5 with its night schedule, and corrections, plus up to 31 days of quarter-hour readings with corrected values. Passwords, Wi-Fi, MQTT, weather, location, account, calibrations, keys, and service tables are excluded. The add-on screensaver and the night schedule are absent from files made by 0.2.16 and earlier, and restoring such a file leaves both unchanged. Those versions refuse files with the new fields. The file is not encrypted. It does not replace the USB launch backup or a NAND image.

On the device, only `air-service` links SQLite. The panel runs the installed service with `--archive-v1` for one [backup request](../services/archive-backup/src/channel.rs) over a private socket. It can read quarter-hours, merge missing observations, check for pending settings or clear a matching record. The service uses the configured archive path and takes a directory lock before accepting the request. This prevents a restarted panel from clearing the marker while a previous import is still running. No HTTP listener is required. Install both programs together.

The HTTP worker validates the archive and asks the owner to confirm on the LCD. The panel checks the requested settings before importing history. A settings-only backup uses the existing atomic display profile writer and requires no history database.

For a backup with measurements, the [restore code](../panel/src/services/backup.rs) requires the supervisor to advertise support for `.restore-v1`. The update and reset paths share the same maintenance reservation. A restore and a reset each refuse to start while the other has a marker on disk. The panel syncs a private marker containing a SHA-256 digest of the allowed settings. The service then [commits](../services/archive-backup/src/storage.rs) the settings record and missing quarter-hours in one SQLite transaction with `synchronous=EXTRA`. Existing measurements, corrections and recorder checkpoints stay intact. The pending record is limited to 4096 bytes. No uploaded archive or credentials are copied into the marker.

After saving the display profile, the panel asks the service to delete the matching record from `panel_restore` and removes the marker last. On the next start the [supervisor](../station/src/supervisor/appliance/reset.rs) invokes the base panel before starting Wi-Fi or the collector. A live panel restart runs the same [recovery](../panel/src/services/backup/recovery.rs) before reading preferences. SQLite first rolls back any unfinished transaction. An empty pending table means there is no profile to apply. A matching record completes the approved settings change while preserving local fields and avoiding a second PM2.5 start. Conflicting reset and restore markers, a malformed record or a mismatched digest stop recovery. Keep the files intact for investigation.

The [interruption tests](../panel/src/services/backup/tests/power.rs) exit a child process at seven import stages and three recovery stages. Host tests also cover 2976 quarter-hours, repeat imports, SQLite integrity and a real station archive with the `reset-sim` feature. A Linux ARM64 container check ran the real display binary against a test supervisor using the production recovery module. It covered a damaged marker, rejection of a direct launch, profile recovery and a second boot after database cleanup. Physical flash power loss still needs a test CGS1.

## USB repair of the confirmed version

The [recovery commands](../INSTALL.md#repair-local-air-over-usb-without-snowapp) use the existing active manifest digest as the only target. They never advance the OTA sequence or select another release. On a failed boot, the dispatcher leaves a volatile `recovery` marker if SnowApp or the watchdog is unavailable. The system starts ADB independently through S30 when `adb_flag` exists.

The CLI checks the manager and supervisor against the released pairs, stages the verified files in RAM and checks the active digest again under the launcher lock. It syncs `disabled` before replacing individual files by rename. Only a verified, synced pair clears `disabled`. A retry after interruption can reuse already repaired files.

Run `cargo test --locked --offline -p cgs1-appliance --lib recovery_` to simulate missing factory programs, USB loss, interruption after the first rename, retry, stale copies and unsafe device states. These tests run the boot and repair scripts in temporary directories. Physical recovery still needs a spare CGS1.
