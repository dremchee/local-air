---
title: Install over USB
description: Check your Qingping CGS1, save its original startup script, try Local Air for one boot and restore the previous interface if needed.
---

# Install Local Air over USB

Try Local Air for **one boot** in desktop Chrome or Edge. The browser loads the firmware and talks to the monitor directly. You only save a small recovery file.

::: warning Check the model first
This preview requires a **first-generation CGS1** with firmware **4.1.8_0287**, a Senseair S8 CO₂ sensor and root access over ADB. Installation and rollback on an unmodified monitor still need testing. Stop if the installer cannot identify the device or startup file.
:::

## USB debugging on the stock firmware {#stock-debug}

Before connecting the CGS1 to your computer, open the developer menu on the touchscreen.

1. Swipe to the screen with the Wi-Fi and brightness controls. Tap the gear to open **Settings**, then select **About**.
2. Tap the **first row** with the device name **seven times**. **Developer Options** opens on the seventh tap.
3. For USB installation, turn on **Adbd Debugging**. The separate **Enable Debug Mode** switch is for debugging the app. Leave **Serial Port Debugging** unchanged.

The developer screen shows a device key. Keep it private and connect the monitor only to a trusted computer. Enabling ADB does not guarantee root access. If the installer reports insufficient permissions, stop.

## Install in the browser {#browser}

Connect one CGS1 with a USB data cable. Keep it charging with at least **50%** battery. [Enable USB debugging](#stock-debug) on the monitor. No ADB software is needed on the computer. Windows may need a WinUSB driver association and Linux may need USB permissions.

The download is a copy of the `start.sh` startup script, about 2 KB. The original Qingping application stays on the monitor. If automatic recovery fails, [import this backup into the USB utility](#optional-browser-download) and [restore startup in the terminal](#usb-rollback).

<UsbInstaller />

1. Choose **Connect CGS1** and select Rockchip. Choose **Save startup backup**. Check that `cgs1-start-….sh` actually appears in Downloads. Keep its original name. **Do not run the file.**
2. Confirm you saved the backup and select **Install Local Air**. Keep the tab open and the cable connected. Local Air runs once until you confirm automatic startup. The wizard requests a restart on supported packages. Restart manually only if prompted.
3. [Complete setup](./guide). Check the clock, touch response and fresh readings. To return to the previous interface, restart again without confirming the trial. If **Return to Qingping** appears after reconnecting, you can also end the trial in the wizard. Confirming this action deletes Local Air settings and history.
4. To keep Local Air, select **Reconnect after restart**. In the same tab, you can continue without another download. If you reopened the wizard, save the backup when prompted. Confirm you tested touch and readings, select **Verify and keep Local Air** and wait for **Automatic startup enabled**. The wizard may request another restart after enabling Wi-Fi updates.

If USB drops, reconnect in the wizard **before restarting** to check the state. If the wizard cannot identify it, stop and save the error message. Avoid repeating a write until you know what completed.

If Local Air already starts automatically, see [Wi-Fi updates](./ota). For an update by USB, [restore the original startup](#usb-rollback) and restart before running the new installer.

## How startup and recovery work {#startup}

The CGS1 needs no extra Linux packages. The installer checks that `SnowApp` and `start.sh` form a recognized pair. It stores Local Air under `/data/.local-air/` and changes application startup. The bootloader, kernel, partition layout, SnowApp and stock fonts stay in place.

1. **Before installation**, download the original startup script. The CLI saves it automatically. The installer includes a copy called `original` on the monitor and builds `launcher` from a template and the original script. After verifying the files and preparing the history database, it atomically replaces `/data/etc/init.d/start.sh` with a hard link to `launcher`. Do not replace `SnowApp` or `start.sh` manually.
2. **On the trial boot**, `launcher` restores the original `start.sh` first, then verifies the bundle and starts Local Air. If touch or readings fail, leave the trial unconfirmed. The next normal restart will load the previous interface.
3. **After confirmation and before enabling OTA**, Local Air temporarily restores the original script on every boot. It schedules itself for the next boot once the collector is taking new samples and the display confirms it is showing them. Keep power connected during this check.

If the display or collector stops responding at startup, the supervisor tries to stop Local Air and restore the original interface. **With OTA enabled**, a separate dispatcher manages startup. If an update fails its trial, the dispatcher first restores the previous working Local Air version. If that also fails, it tries to start the original Qingping application.

The `start.sh` backup restores application startup only. It excludes the flash image, settings and history. Automatic recovery can fail if the data partition or SnowApp is damaged. Back up [Local Air data](./backup) separately.

## Optional terminal installation {#prepare-the-computer-and-monitor}

- For maintenance or recovery after permanent activation, [build the optional CLI](./build#renderer) with `make installer`. Keep that version for the entire trial.
- Make sure `adb` is available in your terminal. Connect one CGS1 with a USB data cable. The battery must be charging or full and at least **50%** charged.
- Keep SnowApp and the stock fonts on the monitor. Local Air reads icons and fonts from these files. SnowApp also provides the recovery interface.

Open a terminal in `tools/target/release`.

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

You can now configure the [web panel](./web), connect [MQTT](./mqtt) or [enable signed updates](./ota#usb-setup).

### Verify automatic startup {#verify-startup}

On the next normal restart before [OTA setup](./ota#usb-setup), run `./local-air status` in the terminal. The `session` field describes the current boot. The `next` field shows what will run on the next boot.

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

## Restore the previous interface {#usb-rollback}

**On the monitor.** Connect external power and charge to at least 50%. Open **Settings → About → Diagnostics**, swipe up and tap **Restore original firmware**. Confirm with **Restore Qingping**. The monitor verifies the original files and restores Qingping startup. Restoration is unavailable during an update.

**Returning from Diagnostics removes Local Air, including its settings, measurement history and update files.** [Download a backup](./backup) first if you need your data. The monitor clears your Local Air settings and history, then removes the remaining files once it detects Qingping running. If it cannot verify the launch within a minute, it leaves the program files in place.

Confirming a return in the USB trial wizard clears only Local Air settings and history. Qingping settings, including shared Wi-Fi networks, stay on the monitor. Automatic recovery and restarting an unconfirmed trial preserve Local Air data.

**Over USB.** Connect this CGS1 to the computer that holds its verified backup. If you only have the browser download, [import it first](#optional-browser-download).

```sh
./local-air rollback
./local-air status
```

The installer restores the saved startup script and asks the running session to stop. Check for `next=stock` and `keep=no`. If the screen has not switched back, restart normally after verification. A previous dashboard startup script still needs its dashboard files to work.

The command-line recovery procedure keeps Local Air programs, settings and history. After returning to the original interface and restarting, you can run a fresh trial with the same or a newer installer.
