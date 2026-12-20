---
title: Install over USB
description: Connect your Qingping CGS1 over USB, try Local Air for one boot and restore the previous interface if needed.
---

# Install Local Air over USB

Try Local Air for **one boot** in desktop Chrome or Edge. The browser loads the firmware and talks to the monitor directly.

::: warning Check the model first
You need a **first-generation CGS1** with firmware **4.1.8_0287**. The [wizard](./setup) automatically checks the CO₂ sensor when you connect over USB.

Package 0.2.5 supports Senseair S8 only. Early boards with **Sensirion SCD30** require a newer package with experimental SCD30 support. Local Air automatically selects the PM2.5 controls after checking the board wiring.

Installation and rollback on an unmodified monitor still need testing. Stop if the installer cannot identify the device or startup file.
:::

## USB debugging on the stock firmware {#stock-debug}

Before connecting the CGS1 to your computer, open the developer menu on the touchscreen.

1. Swipe to the screen with the Wi-Fi and brightness controls. Tap the gear to open **Settings**, then select **About**.
2. Tap the **first row** with the device name **seven times**. **Developer Options** opens on the seventh tap.
3. For USB installation, turn on **Adbd Debugging**. The separate **Enable Debug Mode** switch is for debugging the app. Leave **Serial Port Debugging** unchanged.

On stock firmware **4.1.8_0287**, enabling **Adbd Debugging** is enough. The wizard checks permissions before writing to the monitor. Stop if the check fails.

The developer screen shows a device key. Keep it private and connect the monitor only to a trusted computer.

## Install in the browser {#browser}

Connect one CGS1 with a USB data cable. Keep it charging with at least **50%** battery. [Enable USB debugging](#stock-debug) on the monitor. No ADB software is needed on the computer. Windows may need a WinUSB driver association and Linux may need USB permissions.

The wizard automatically saves the original `start.sh` startup script on the monitor. **Downloading a copy to your computer is optional.** An extra copy (about 2 KB) can help with [USB recovery](#usb-rollback) if the original becomes inaccessible. If you download `cgs1-start-….sh`, keep its original name and **do not run it**.

<UsbInstaller />

### Update an existing installation {#usb-update}

If Local Air is already installed through this site, the wizard updates it in place. The CGS1 needs a working update manager. Only the computer needs internet access. We recommend [downloading a backup](./backup) first.

1. Connect the monitor, select **Connect CGS1** and choose Rockchip. Skip the stock menu instructions if debugging is already enabled.
2. Check both versions and select **Update**. Settings and measurement history stay on the monitor.
3. Keep power connected. The CGS1 restarts automatically and checks the new programs. Check the version in **About**.

The CGS1 can restore the previous version if startup fails. If the wizard cannot identify the installation, save the error message. Avoid restoring Qingping through Diagnostics during an update. This deletes Local Air data.

### First installation {#first-install}

1. Choose **Connect CGS1**, select Rockchip and wait for the compatibility check.
2. Select **Install Local Air**. Wait for the transfer to finish. Keep power connected. Restart the CGS1 manually only if prompted.
3. [Complete setup](./guide) on the CGS1. Check the clock, touch response and fresh readings. Until you confirm installation, another restart restores the previous interface.
4. On the CGS1 home screen tap **Installation → Install**. Wait for **Installation complete**. Checks take at least 15 seconds.
5. Tap **Restart** to use all Local Air features. Keep power connected. If you see **Done** instead of **Restart**, tap **Done** and restart the CGS1 manually.

You can close the browser after the transfer.

If USB drops, reconnect in the wizard **before restarting** to check the state. If the wizard cannot identify it, stop and save the error message. Avoid repeating a write until you know what completed.

See also [Wi-Fi updates](./ota).

## How the trial keeps you safe {#startup}

Local Air changes only which programs start on the CGS1. The bootloader, kernel, partitions, the stock SnowApp and its fonts stay in place, and the original startup script is saved on the monitor before anything changes.

- **The first boot is a trial.** If touch or readings fail, do not confirm. The next restart brings back the stock interface.
- **After confirmation, Local Air watches itself.** If the display or the sensor service stops responding, the monitor returns to the stock app on its own.
- **Updates have a fallback.** A failed [Wi-Fi update](./ota) returns to the previous Local Air version, and if that also fails, to the stock app.

The startup backup restores how the monitor starts, not your data. Back up [settings and history](./backup) separately. The [command-line page](./cli#startup-internals) describes the startup files in detail.

## Restore the previous interface {#usb-rollback}

**On the monitor.** Connect external power and charge to at least 50%. Open **Settings → About → Diagnostics**, swipe up and tap **Restore original firmware**. Confirm with **Restore Qingping**. The monitor verifies the original files and restores Qingping startup. Restoration is unavailable during an update.

**Returning from Diagnostics removes Local Air, including its settings, measurement history and update files.** [Download a backup](./backup) first if you need your data. The monitor clears your Local Air settings and history, then removes the remaining files once it detects Qingping running. If it cannot verify the launch within a minute, it leaves the program files in place.

Before confirmation, **Installation → Return to Qingping** preserves Local Air settings and history. Older releases with a return button in the browser clear these data after explicit confirmation. Restarting without confirming preserves them.

**Over USB.** See [restore over USB](./cli#usb-rollback) with the command-line installer. It keeps Local Air settings and history.
