# Back up settings and history

Local Air saves your settings and up to 31 days of 15-minute readings to one JSON file, so you can keep your own copy of the room history and restore it later. Download a copy before a firmware change or a major settings edit. You can restore it from the [web panel](./web#login) while Local Air is running.

| What you want to recover | What to keep |
| --- | --- |
| Screen preferences and indoor measurements | `local-air-backup.json` from **System** |
| The device's original startup script | A separate [USB startup backup](./cli#usb-backup) for this CGS1 |
| Firmware for an update | A compatible [signed update package](./ota) |

The JSON file is unencrypted. It can reveal when a room was occupied. Keep it in a private folder. It contains no boot files or full device image.

## Download a copy {#download-a-copy}

1. Sign in on a trusted network. Open **System → Settings and history**.
2. Select **Download backup** and wait for the browser to finish saving `local-air-backup.json`.
3. Check that the file is nonempty. You can add a date to the filename, keeping the `.json` extension. Keep the previous known-good copy until you have checked the new one.

The feature is unavailable during a pending or trial update. Wait for the [update](./ota) to finish.

## What travels with the file {#what-travels-with-the-file}

| Included | Stays on the device |
| --- | --- |
| Automatic and manual brightness, battery percentage, screen saver, including one from an add-on, display timeouts and night hours | Web access switch, login, Wi-Fi profiles, MQTT configuration, passwords and keys |
| Language, 12/24-hour format, swipe wrapping and transition effect | City, weather service, time zone, clock correction and time servers |
| Temperature and tVOC units, PM2.5 standard, enabled state and night schedule, five display offsets | Add-ons themselves, calibration state, sensor reset commands and internal counters |
| Up to 31 days of quarter-hour indoor readings, including original and corrected values | Recorder checkpoints, service state and outdoor forecasts |

Files made by version 0.2.16 or earlier contain neither the PM2.5 night schedule nor an add-on's screen saver. Restoring one leaves both as they are. To restore a newer file, update Local Air first.

The recorder retains up to **2,976** quarter-hour samples. The [30-day chart](./sensors#history) derives its ranges from those samples. Keeping an old file does not extend the device's rolling retention window.

## Restore {#restore}

1. Save a copy of the current settings first. Check the [device clock](./guide#clock) and close any settings editors on the CGS1.
2. Open **System → Settings and history**. Choose the original, unedited JSON file. The maximum size is **512 KiB**. The supported format is `local-air.cgs1.v1`.
3. Select **Restore backup**. Check the request on the CGS1 and tap **Allow** within 45 seconds. Reject any request you did not initiate.
4. Wait for the browser to reload the settings. Check a known value, such as the temperature unit, and open a sensor's history.

Existing quarters win. For example, if the device already has 10:00 and the file contains 10:00 and 10:15, only the missing 10:15 quarter is eligible. The entire 10:00 sample stays intact, including any missing channels. Expired quarters are skipped. A future timestamp can block restoration.

## If restoration is interrupted {#if-restoration-is-interrupted}

If power fails while importing a backup with history, wait for Local Air to start and check the settings and chart. If the monitor had already saved the new readings, it will finish applying the settings automatically. Otherwise the previous data stays in place. You can upload the same file and confirm again on the monitor. Existing readings will stay intact.

For a file without history, the monitor saves all settings in one operation. After a restart you will see either the previous or the restored settings.

If the file is rejected, check its extension, size, format and device time. Keep the original file intact. See [Troubleshooting](./troubleshooting) if the problem persists.
