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

## Main differences {#daily-use}

| | Stock CGS1 | Local Air |
| --- | --- | --- |
| Vendor account | Phone access goes through [Qingping Home or Mi Home](https://www.qingping.co/air-monitor/) and a vendor account. | No account. During a 10-minute capture, the monitor talked only to the local MQTT broker. |
| 15-minute history | 24 hours (96 readings). Older days keep only daily lows and highs. | [31 days](./sensors#history) (2,976 readings), on the display and in a browser. |
| Settings from a phone | Only through the vendor app. | The [web panel](./web) on your home network: display, sensors, Wi-Fi, time, weather and MQTT. |
| Home Assistant | Needs [Private Access](https://developer.qingping.co/private/access-instructions) and a compatible integration, or manual MQTT setup. | [Discovery](./mqtt/home-assistant) adds all five readings. Each has its own availability, so a warming sensor shows as unavailable instead of a stale number. |
| Backup | History stays inside the stock app. | [Export settings and history](./backup) as JSON and restore them on the device. |
| Updates | The manufacturer decides what to ship and when. | [Signed updates over Wi-Fi](./ota) after a [trial boot](./install). A failed update rolls back on its own. |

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
