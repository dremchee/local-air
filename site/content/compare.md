---
title: Local Air vs. stock Qingping firmware
description: Compare everyday use, local history, Home Assistant, network traffic, updates and recovery on a first-revision CGS1.
---

# Why choose Local Air?

**Choose Local Air if you want the CGS1 to work with your own network and Home Assistant without registering the monitor with a vendor.** You can read the screen offline, change settings from your phone over the LAN and publish readings directly to a broker you control.

Keep the stock software if you rely on Qingping Home, Mi Home, vendor-hosted remote access or the manufacturer's update process. Local Air leaves the factory application on the device, but it does not run those integrations while Local Air is active.

This comparison covers the first-revision CGS1 with a Senseair S8 and stock firmware `4.1.8_0287`. The screenshots show a preview of Local Air with sample data.

<div class="screens mixed">

[![CGS1 showing CO₂ at 460 ppm and four smaller sensor cards](/screens/cgs1-indoor.png)](/screens/cgs1-indoor.png)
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
| Home Assistant | Needs [Private Access](https://developer.qingping.co/private/access-instructions) and a compatible integration, or manual MQTT setup. | [Discovery](./mqtt/home-assistant) adds five air readings and, on supported builds, [illuminance](./mqtt/messages#illuminance). Each has its own availability, so a warming sensor shows as unavailable instead of a stale number. |
| Backup | History stays inside the stock app. | [Export settings and history](./backup) as JSON and restore them on the device. |
| Updates | The manufacturer decides what to ship and when. | [Signed updates over Wi-Fi](./ota) after a [trial boot](./install). A failed update rolls back on its own. |

## Written from scratch in Rust {#rust}

Local Air uses none of the stock code. The sensor service, the supervisor and the display app are new Rust programs. The interface on the display was redrawn from scratch and renders on the Mali-400 GPU. The stock Qt app stays on the device, untouched, for rollback.

Before writing Local Air, we described 41 features of the stock firmware in a [feature matrix](https://github.com/dremchee/local-air/blob/main/station/docs/MATRIX.md): measurements and history, screens and settings, network and integrations, startup and recovery. Each feature got a test, and Local Air was built against that list.

| | Measured on the CGS1 |
| --- | --- |
| Smooth display | Swipes, chart scrolling and the brightness slider run at 60 fps. The slowest frame across all three took 17 ms. [Display measurements](https://github.com/dremchee/local-air/blob/main/panel/docs/GPU.md#lcd-measurements) |
| Less memory | About 33–38 MiB for all of Local Air, display included, against about 50 MiB for SnowApp alone. [Memory](https://github.com/dremchee/local-air/blob/main/panel/docs/COMPARE.md#memory-snapshots-with-the-lcd-active-december-15-2026) |
| Light background work | The sensor service and the supervisor together use about 2% of one CPU core. [Load](https://github.com/dremchee/local-air/blob/main/panel/docs/COMPARE.md#standalone-mode-on-the-first-generation-cgs1) |

## What is fixed and added {#changes}

**Fixed**

- **A frozen screen no longer stops the monitor.** In the stock firmware, the screen and the sensors live in one app, SnowApp, and the watchdog script only checks that its process exists, so it does not notice a hung app. In Local Air the display and the sensor service are separate programs. A frozen display restarts in about 12 s while the sensors keep recording.
- **Each history point is consistent.** SnowApp built a 15-minute record from values of different ages, 0.4 to 1.4 s apart. Local Air takes each reading's latest sample at the quarter-hour boundary.
- **The PM2.5 fan can stay quiet at night.** The stock firmware can only switch the PM2.5 sensor on or off, and while it is on, its fan runs all the time and can be heard in a quiet bedroom. Local Air can [pause the sensor at night](./sensors#night) or wake it for 90 s every 15, 30 or 60 minutes. The night window is 23:00–07:00 by default, or the same hours as the display.
- **Logs do not wear the flash.** The stock firmware writes about 2 MB of logs to flash every day. Local Air writes a [debug log](./web#debug-log) only after you turn it on, and keeps it within 768 KiB.
- **The monitor joins any saved Wi-Fi network in range.** The stock firmware leaves only the last selected one enabled.

**Added**

- [Weather forecast](./interface) on the display, from a provider you choose, and screensavers including a flip clock.
- [Three page transition effects](./interface/navigation#navigation), wrap-around swiping and a choice of the main reading.
- A [settings menu of 15 tiles](./interface/settings#settings).
- A [PM2.5 standard switch](./interface/readings#details) and a shared temperature and humidity diagram.
- A diagnostics page: sensor status, battery, memory, storage and a file integrity check.
- The [web panel](./web), [JSON backup](./backup), [Home Assistant Discovery](./mqtt/home-assistant), your own time servers and [signed updates over Wi-Fi](./ota).
- [Your own screens](./develop) in Rust, written in a simulator on a Mac.

## What stays local {#network}

Indoor measurements, history and on-device controls work without internet access. The web panel and a local broker need a LAN. Weather, city search and public time servers can still generate internet traffic. Choose local services where available and disable features you do not use.

HTTP and MQTT are unencrypted, so use a trusted network and keep the ports private.
