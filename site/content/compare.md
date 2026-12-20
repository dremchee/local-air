---
title: Local Air vs. stock Qingping firmware
description: Compare everyday use, local history, Home Assistant, network traffic, updates and recovery on a first-revision CGS1.
---

# Why choose Local Air?

**Choose Local Air if you want the CGS1 to work with your own network and Home Assistant without registering the monitor with a vendor.** You can read the screen offline, change settings from your phone over the LAN and publish readings directly to a broker you control.

Keep the stock software if you rely on Qingping Home, Mi Home, vendor-hosted remote access or the manufacturer's update process. Local Air leaves the factory application on the device, but it does not run those integrations while Local Air is active.

This comparison covers the first-revision CGS1 with a Senseair S8 and stock firmware `4.1.8_0287`. The screenshots show a preview of Local Air with sample data.

<div class="screens mixed">

[![CGS1 showing CO₂ at 761 ppm and four smaller sensor cards](/screens/cgs1-indoor.png)](/screens/cgs1-indoor.png)
*CGS1 · Indoor air*

[![English web panel showing all five indoor readings and the settings menu](/screens/web-overview.png)](/screens/web-overview.png)
*Web panel · Overview*

</div>

[Explore the touchscreen](./interface) to compare transition effects and see the settings, weather charts and screen savers.

## What changes in daily use {#daily-use}

| Task | Stock CGS1 | Local Air |
| --- | --- | --- |
| View readings | The display works offline and shows 24-hour and 30-day charts. | Open the same [two charts](./sensors#history) on the monitor **or in a browser on your LAN**. No app or Home Assistant required. |
| Keep 15-minute readings | **24 hours** (96 readings) in the stock database we checked. For 30 days it keeps daily lows and highs. | **Up to 31 days** (2,976 readings). [Download the JSON backup](./backup#download-a-copy) to inspect individual readings from earlier days. |
| Investigate a peak | The monitor has daily and monthly charts and information screens. | The [charts](./interface/history#history) remember your selection and scroll position for each period. Return from the information screen to the same sample. |
| Understand a rating | The monitor provides colour scales and explanations. | [Reading details](./interface/readings#details) show the live value, thresholds and marker. Change the PM2.5 standard here or explore temperature and humidity on a shared diagram. |
| Personalise navigation | Swipe to move between home pages. | Compare [three transition effects](./interface/navigation#navigation), enable wrap-around and choose the main reading. Find related settings in a [15-tile menu](./interface/settings#settings). |
| Change settings from a phone | [Qingping Home and Mi Home](https://www.qingping.co/air-monitor/) availability depends on region and setup. | Open the [device web panel](./web) by IP address. Manage the display, sensors, network, time, weather and MQTT. Disable web access from the LCD. |
| Use a private broker | [Private Access](https://developer.qingping.co/private/access-instructions) and compatible integrations exist. The test device already had a local broker profile. | Configure a broker on the display or in the browser. Qingping mode preserves the existing message format. |
| Add sensors to Home Assistant | Reading Qingping messages requires a compatible integration or manual MQTT setup. | Enable [Home Assistant Discovery](./mqtt/home-assistant) in Local mode to add all five sensors. |
| Set up weather and time | The manufacturer selects the services. | Choose a [weather provider](./web#weather) and set your own NTP servers. |
| Handle missing readings | Behaviour depends on the receiving integration. | Local mode reports availability per channel and for the device. A warming, disabled or stale sensor stops publishing numbers. |
| Check the device | The factory UI provides its own device and network information. | Inspect sensor status, battery, RAM, storage, rendering mode and build IDs. Run a file integrity check. |
| Keep a copy | The stock application manages its own history. | [Export settings and readings](./backup) as JSON. Restore missing quarter-hour samples without overwriting existing ones. Save the original startup file separately over USB. |
| Update and recover | The manufacturer provides the update process. | [Try one boot](./install) before making it permanent. Prepared installations can accept [signed files over Wi-Fi](./ota) and return to the previous version if the trial fails. |

## Example — a ventilation automation {#example}

Suppose the CO₂ sensor is warming up while temperature and humidity are already available. In [Local mode](./mqtt), Home Assistant can keep displaying those two readings and mark CO₂ unavailable. Set your automation to act only on a fresh numeric CO₂ value. An old retained MQTT message or a missing value should never count as a fresh low reading.

## What happened a week ago? {#archive}

Say you opened a window at 19:00 last Tuesday. The 30-day chart on either firmware shows how high and low CO₂ went that day. It cannot tell you what changed after 19:00.

On the CGS1 we checked, the stock SQLite database `/data/etc/Snow.db` kept individual 15-minute readings for the last day. Local Air leaves that file untouched and records its own history in `/data/.local-air/history.sqlite3`. Open **System → Settings and history** and [download a backup](./backup#download-a-copy) to compare the samples at 19:00, 19:15 and 19:30. This works even if the broker was offline, provided the monitor was recording. MQTT resumes live readings after reconnecting.

## What we measured on a real CGS1 {#evidence}

Every claim on this page was checked on a first-revision CGS1 over USB. The details and the commands to repeat each check are in the repository.

| Claim | What the device showed |
| --- | --- |
| No traffic to the vendor | With Local Air running, SnowApp, MiIO and the Qingping services are not in the process list. A 10-minute capture of outgoing Wi-Fi traffic found packets only to the local MQTT broker: no DNS lookups, no time servers, no external addresses. [Network check](https://github.com/dremchee/local-air/blob/main/station/docs/NETWORK.md#no-connections-to-the-manufacturer) |
| Same readings as stock | Local Air reproduces the stock processing for every sensor, including the temperature self-heating correction and the TVOC curve. Over the same quarter-hour, CO₂, temperature, humidity and TVOC matched SnowApp exactly. [Reading comparison](https://github.com/dremchee/local-air/blob/main/station/docs/LIVE.md#readings-match-snowapp) |
| One value everywhere | The display, the local API, Home Assistant over MQTT and the saved history showed the same numbers at every checked quarter-hour. [Cross-check](https://github.com/dremchee/local-air/blob/main/station/docs/LIVE.md#results-on-the-device) |
| History survives | After each update, reboot, shutdown from the display and a hard power loss, every saved 15-minute reading stayed identical. [Device checks](https://github.com/dremchee/local-air/blob/main/station/docs/APPLIANCE.md#verified-on-the-device) |
| Recovers on its own | A frozen screen is restarted within about 12 s while the sensors keep recording. If the sensor service fails, the monitor returns to the stock SnowApp by itself. After a broker restart, MQTT reconnects in about 8 s. [Supervision](https://github.com/dremchee/local-air/blob/main/station/docs/APPLIANCE.md#how-the-protection-works) |
| Uses less memory | 34–38 MiB for the whole of Local Air (display, sensors and supervisor) against 52 MiB for SnowApp alone. These are snapshots taken at different moments, not a controlled benchmark. [Memory snapshots](https://github.com/dremchee/local-air/blob/main/panel/docs/COMPARE.md#memory-snapshots-with-the-lcd-active-december-15-2026) |

## What stays local {#network}

Indoor measurements, history and on-device controls work without internet access. The web panel and a local broker need a LAN. Weather, city search and public time servers can still generate internet traffic. Choose local services where available and disable features you do not use.

HTTP and MQTT are unencrypted, so use a trusted network and keep the ports private.

## What still needs field testing {#limits}

The automated tests cover signature rejection, interrupted switching, rollback and history import. The browser backup flow has been tested with simulated USB transfers and a real startup file. A complete first install on an untouched unit, direct browser USB transfers and an interrupted OTA cycle still need hands-on validation. You can download the original startup file from the device through this website. Use the [USB installer](./install) for the first installation.

The project changes the programs that start on the CGS1. It leaves the bootloader, kernel and sensors in place. A new interface cannot establish an improvement in physical sensor accuracy. MQTT publishes readings but does not accept settings yet.

The full list of stock features and their Local Air status is in the [feature matrix](https://github.com/dremchee/local-air/blob/main/station/docs/MATRIX.md).
