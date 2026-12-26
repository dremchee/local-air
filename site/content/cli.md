---
title: Command-line installer
description: Install, keep, check and roll back Local Air from a terminal with the local-air utility.
---

# Command-line installer

The [browser wizard](./install#browser) is the usual way to install Local Air. Use the `local-air` utility for maintenance, recovery, or when the browser cannot reach the monitor over USB.

## Prepare the computer and monitor {#prepare-the-computer-and-monitor}

- For maintenance or recovery after permanent activation, [build the optional CLI](./build#renderer) with `make installer`. Keep that version for the entire trial.
- Make sure `adb` is available in your terminal. Connect one CGS1 with a USB data cable. The battery must be charging or full and at least **50%** charged.
- Keep SnowApp and the stock fonts on the monitor. Local Air uses system Roboto for text and DIN Condensed for digits and embeds its own graphics. SnowApp provides the recovery interface.

Open a terminal in `target/release`.

```sh
./local-air info
./local-air check
```

`info` shows the two packaged build IDs offline. Save the IDs for comparison after the restart. `check` reads the connected device's configuration and checks startup compatibility, power and free space in `/data` and `/tmp`. Resolve any errors before installing.

## Save the original startup script {#usb-backup}

`install` automatically saves a copy before changing startup. To make a separate check beforehand, run the following command with the CGS1 connected.

```sh
./local-air backup
```

The installer stores the file at `~/Qingping Backups/CGS1-<USB serial SHA-256>/start.sh`. Keep the directory private and preserve its permissions when moving it to another computer. An existing backup must pass verification and is never overwritten.

This file restores the way the monitor starts. It contains only the startup script. Save [Local Air settings and history](./backup) separately once the web panel is available.

### Optional browser download {#optional-browser-download}

On a computer, open this page over HTTPS in a browser with WebUSB support, such as Chrome or Edge. Choose the backup download below and select the connected Rockchip device. The connection test only checks whether the browser can claim the USB interface.

<UsbProbe />

The browser reads the startup script and checks its SHA-256 against the supported originals. If Local Air has replaced the script, the browser also checks the copy stored on the monitor. Only a recognized file is offered for download.

1. Check your downloads for `cgs1-start-<serial hash>.sh`. Keep the exact name shown above. Remove a duplicate suffix such as `(1)` if the browser added it. **Do not run the file.**
2. Leave the same CGS1 connected. In the installer directory, type `./local-air import-backup`, add a space, drag the downloaded file into the terminal and press Enter.
3. Look for `Verified USB backup`. The installer checks the filename against this device's serial number and the contents against its SnowApp variant. Import only writes to the computer.

If the browser reports a busy interface, close other ADB tools. Running `adb kill-server` on the computer ends **all** its ADB sessions. For an authorization prompt or an unsupported browser, use `./local-air backup` in the terminal.

## Start the trial {#trial}

```sh
./local-air install
```

The installer verifies the backup, transfers the programs through the monitor's RAM, checks their hashes on flash and prepares the SQLite history database. It changes the application startup script at `/data/etc/init.d/start.sh`. The bootloader, kernel and partition layout stay in place.

Wait for **`Trial armed`**. Restart the monitor normally once. The installer leaves the restart to you. If the USB connection drops, [check the startup state](#usb-interrupted) first.

## Test and keep Local Air {#keep}

1. Complete the [first-run setup](./guide). Check that the clock is correct, fresh readings appear and the display responds to touch. Tap the chart icon on the large card to open its [history](./sensors#history). New history can be sparse while samples accumulate.
2. Reconnect the same CGS1 if necessary and run `./local-air status`. Wait for `session=ready`. During the trial, `next=stock` and `keep=no` are expected.
3. While the trial is still running, use the **same installer** to enable automatic startup.

```sh
./local-air keep
./local-air status
```

`keep` checks the running collector and display, their installed files and the history database. Look for `Automatic startup enabled`, then `next=appliance` and `keep=yes`. No second restart is required. If the clock is unavailable, set the date and time on the monitor and retry while the trial is still active.

You can now configure the [web panel](./web), connect [MQTT](./mqtt) or [enable signed updates](#ota-enable).

### Verify automatic startup {#verify-startup}

On the next normal restart before [OTA setup](#ota-enable), run `./local-air status` in the terminal. The `session` field describes the current boot. The `next` field shows what will run on the next boot.

| State | What to do |
| --- | --- |
| `session=starting`, `next=stock`, `keep=yes` | Checks are in progress. Wait and repeat `status`. Avoid restarting or reinstalling. |
| `session=ready`, `next=appliance`, `keep=yes` | Automatic startup is confirmed. Check again to see `cycle` and `displayed` advance. |
| `session=returned` or `next=unknown` | Save the output and see [troubleshooting](./troubleshooting). Leave `start.sh` intact. |

## Recover after a USB interruption {#usb-interrupted}

A command may have finished on the monitor even if its reply never reached your computer. Reconnect **before restarting** and run `./local-air status`. Compare `next-panel` and `next-station`, when present, with `./local-air info`.

| Last action and reported state | Next step |
| --- | --- |
| `install` · `next=stock`, `keep=no`, `session=inactive` | Repeat `check` and `install` with the same installer. It rechecks existing files and can finish interrupted database setup. |
| `install` · `next=appliance`, `keep=no`, both IDs match | The trial is armed. Restart once. |
| `keep` · `next=stock`, `keep=no`, `session=ready` | Run `keep` again while the trial is active. |
| `keep` · `next=appliance`, `keep=yes`, both IDs match | Automatic startup is already enabled. |
| `rollback` · reply lost | Repeat `rollback` from the same computer. Verify `next=stock` and `keep=no`. |

If power failed during a write, check startup and data integrity first. If the IDs differ, the state is unclear or the database profile does not match the board, stop and save the output. Leave the files intact and see [troubleshooting](./troubleshooting).

## Enable Wi-Fi updates {#ota-enable}

The browser installer enables [Wi-Fi updates](./ota) on its own. Use these steps only if **Settings → System update** still says they are unavailable.

1. Complete the [trial and activation](#keep) using an installer that supports `ota-enable`. Keep the same installer, the backup and the monitor together.
2. Obtain the release publisher's **32-byte Ed25519 public key**. Verify its fingerprint through a trusted channel before installing it. The project publishes [its own](./signing#fingerprint). Anyone holding the matching private key can sign programs for your monitor. If you maintain your own releases, see [signing packages](./signing).
3. Connect the same monitor by USB, charging and at least **50%** charged. Open a terminal in the installer directory. The example assumes the verified public key is named `release.pub`.

```sh
./local-air status
./local-air ota-enable release.pub
./local-air status
```

Before enabling updates, expect `session=ready`, `keep=yes` and `next=appliance`. The installer must be the same version as the installed Local Air, also if that was installed in the browser. It checks the running pair against its own packaged files, verifies your backup and installs the startup dispatcher and trusted key. When `status` shows `next=ota`, **restart the monitor normally once**. If USB disconnects, read `status` before retrying. Changing the trusted key or dispatcher later also requires USB.

After a [return to SnowApp](./install#usb-rollback) and a new installation, run these steps again. They clear what the earlier installation left, such as a downloaded release, and keep the number of the last one installed.

### Update on battery {#ota-refresh}

If Local Air was installed over USB before version 0.2.14, its startup scripts require a cable for every update. Replace them once with a newer installer, under the same conditions and with the same public key:

```sh
./local-air ota-refresh release.pub
```

Restart the monitor afterwards. The command replaces the scripts of any release since 0.2.6. The installer keeps the previous scripts on the computer, and `./local-air ota-undo` puts them back. If USB disconnects, repeat the command.

## Restore over USB {#usb-rollback}

Terminal rollback requires a verified copy of the startup script on your computer. If you downloaded it in the browser, [import it first](#optional-browser-download). Otherwise [run `./local-air backup`](#usb-backup): the utility saves the original if it is still accessible on the monitor and passes verification.

```sh
./local-air rollback
./local-air status
```

The installer restores the saved startup script and asks the running session to stop. Check for `next=stock` and `keep=no`. If the screen has not switched back, restart normally. A previous dashboard startup script still needs its dashboard files to work.

This rollback keeps Local Air programs, settings and history. After returning and restarting, you can run a fresh trial with the same or a newer installer.

## How the startup change works {#startup-internals}

The CGS1 needs no extra Linux packages. The installer checks that `SnowApp` and `start.sh` form a recognized pair. It stores Local Air under `/data/.local-air/` and changes application startup. The bootloader, kernel, partition layout, SnowApp and stock fonts stay in place.

1. **Before changing startup**, the installer saves the startup script as `original` on the monitor. The CLI also saves a copy on your computer. The installer builds `launcher` from a template and the original script. After verifying the files and preparing the history database, it atomically replaces `/data/etc/init.d/start.sh` with a hard link to `launcher`. Do not replace `SnowApp` or `start.sh` manually.
2. **On the trial boot**, `launcher` restores the original `start.sh` first, then verifies the bundle and starts Local Air. If touch or readings fail, leave the trial unconfirmed. The next normal restart will load the previous interface.
3. **After confirmation and before enabling OTA**, Local Air temporarily restores the original script on every boot. It schedules itself for the next boot once the collector is taking new samples and the display confirms it is showing them. Keep power connected during this check.

If the display or collector stops responding at startup, the supervisor tries to stop Local Air and restore the original interface. **With OTA enabled**, a separate dispatcher manages startup. If an update fails its trial, the dispatcher first restores the previous working Local Air version. If that also fails, it tries to start the original Qingping application.

The `start.sh` backup restores application startup only. It excludes the flash image, settings and history. Automatic recovery can fail if the data partition or SnowApp is damaged. Back up [Local Air data](./backup) separately.
