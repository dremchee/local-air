# Troubleshooting

Choose the symptom below. Keep the current installation and backups intact while you check what happened.

## USB or startup problem {#startup}

- **The installer cannot find the monitor.** On the stock firmware, check [Adbd Debugging](./install#stock-debug) and the USB data cable. If you use the terminal, run `adb devices`. Look for a single connected CGS1 in the `device` state. If `check` rejects a firmware version or reports insufficient space, stop and review [installation requirements](./install).
- **USB disconnected during a command.** Reconnect in the [USB wizard](./install#browser) before restarting. If you used the terminal, save the output of `./local-air status` and follow the [interruption guide](./cli#usb-interrupted) for your combination of `next`, `keep` and `session`.
- **Status shows `next=stock`.** This is expected during `session=starting` with `keep=yes`. Wait for the [startup check](./cli#verify-startup).
- **The factory interface returned.** A one-time trial can end this way. Check [trial status](./cli#keep). If `keep=yes` and the factory interface keeps returning, record the status before attempting recovery.
- **The panel stopped starting after cleanup.** Local Air needs the original SnowApp and device fonts. Preserve the remaining files and the [USB startup backup](./cli#usb-backup).

## Missing readings, gaps or a blank clock {#readings}

1. Check the [clock and time zone](./guide#clock) if dates are wrong or multiple charts have gaps.
2. For one sensor, check the warm-up timer and [PM2.5 night schedule](./sensors#night). Wait through the next quarter-hour boundary.
3. Open [Diagnostics](./web#diagnostics). Compare sample age and error counts across two updates. If the raw value differs from the card, check [units and offsets](./sensors#offsets).

If charts have long gaps or are empty after a restart, the history file may have been damaged, for example by a power loss. Local Air then starts a new one, copies the measurements it can still read and keeps the last damaged file on the device as `/data/.local-air/history.sqlite3.damaged`. The missing measurements can be [restored from a backup](./backup).

## Browser unreachable or sign-in pending {#browser}

Use the current HTTP address from **Settings → Web interface**. Check that Wi-Fi access is on and that guest isolation or a VPN is not blocking local traffic. For a pending first login, compare the requesting address on the CGS1 and respond within 45 seconds. Only one request can wait. After repeated failures, wait for the pause to expire before [signing in again](./web#login).

If the monitor joined a different saved network, its address has changed too. Open the new address, or forget the network you do not want under **Wi-Fi**.

## Weather or Home Assistant is missing {#services}

- For weather, check the clock and saved city, then [test the source](./web#weather). A current-only provider cannot supply daily ranges.
- For Home Assistant, check the broker connection first. If it is connected, check the topic format and Discovery settings in the [MQTT guide](./mqtt).

## Update or restore did not finish {#recovery}

Read **System** before uploading anything again. If an update is pending, in a trial or rolled back, check the [update state](./ota#recovery). If a JSON restore was interrupted, wait for Local Air to start and [check settings and history](./backup#if-restoration-is-interrupted) before retrying.

## What to include in a report {#report}

Record the panel and collector versions, time of failure, exact message, steps to reproduce and relevant diagnostic counters. If the problem repeats, attach the [debug log](./web#debug-log). For USB issues include the status fields. Remove serial numbers, addresses, keys and passwords. Keep backup files private.
