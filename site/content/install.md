---
title: Install over USB
description: Connect your Qingping CGS1 over USB, try Local Air for one boot and restore the previous interface if needed.
---

# Install Local Air over USB

The installer runs in desktop Chrome or Edge and writes to the monitor over USB. You do not need ADB or any other software. The first boot is a trial: until you confirm it, a restart brings back the stock interface.

<p class="setup-link"><a href="./">Open the install wizard →</a></p>

## Before you start {#before}

- A first-generation CGS1 with stock firmware `4.1.8_0287`. The wizard checks the model and the CO₂ sensor before it writes anything. Early boards with a Sensirion SCD30 are supported experimentally.
- A USB data cable and at least 50% battery. Keep the monitor on power for the whole install.
- On Windows the monitor may need the WinUSB driver, and on Linux, permission to access USB devices.

## Turn on USB debugging {#stock-debug}

1. On the CGS1, swipe to the screen with the Wi-Fi and brightness buttons, tap the gear and open **About**.
2. Tap the first row, with the device name, seven times. **Developer Options** opens.
3. Turn on **Adbd Debugging**. Leave the other switches as they are.

The developer screen shows a device key. Keep it private and connect the monitor only to a computer you trust.

## Install {#browser}

1. In the [wizard](./), select **Connect CGS1**, choose Rockchip and wait for the compatibility check.
2. Select **Install Local Air** and wait for the transfer to finish. Restart the CGS1 only if the wizard asks you to. After the transfer you can close the browser.
3. [Set up the CGS1](./guide) and check the clock, touch and fresh readings.
4. On the home screen tap **Installation → Install** and wait for **Installation complete**. The checks take at least 15 seconds.
5. Tap **Restart**. If you see **Done** instead, tap it and restart the CGS1 yourself.

The wizard saves the original startup script on the monitor before it changes anything. You can also download a copy to your computer (`cgs1-start-….sh`, about 2 KB) for [USB recovery](#usb-rollback). Keep its name and do not run it.

If USB disconnects, reconnect in the wizard before you restart the monitor and check what it reports. Do not repeat the install until you know what was written.

## Update {#usb-update}

If Local Air was installed from this site, the wizard updates it in place. Settings and history stay on the monitor. [Download a backup](./backup) first to be safe.

1. Connect the monitor in the [wizard](./) and choose Rockchip.
2. Compare the two versions and select **Update**.
   A version already downloaded over Wi-Fi but not installed is replaced.
3. The CGS1 restarts and checks the new version. If it fails to start, the previous version comes back. Check the version in **About**.

Updates also arrive [over Wi-Fi](./ota).

## How the trial keeps you safe {#startup}

Local Air changes only which programs start. The bootloader, kernel, partitions and the stock SnowApp stay in place.

If touch or readings fail on the first boot, do not confirm, and restart. After you confirm, the monitor returns to the stock app on its own if the display or the sensor service stops responding. A failed [Wi-Fi update](./ota) goes back to the previous Local Air version first, then to the stock app.

The saved startup script restores how the monitor starts, not your data. Back up [settings and history](./backup) separately. Startup files are described on the [command-line page](./cli#startup-internals).

## Restore the stock interface {#usb-rollback}

**Before you confirm the install**, tap **Installation → Return to Qingping**. Local Air settings and history stay on the monitor.

**After you confirm**, open **Settings → About → Diagnostics**, scroll down and tap **Restore original firmware**, then **Restore Qingping**. The monitor needs external power and at least 50% battery. This removes Local Air with its settings and history, so [download a backup](./backup) first. It is not available during an update.

**Over USB**, use the [command-line installer](./cli#usb-rollback). It keeps Local Air settings and history.
