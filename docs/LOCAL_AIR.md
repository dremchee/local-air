# Local Air and the Qingping CGS1 stock firmware

Comparison for the first-generation CGS1 with stock version 4.1.8_0287 and a Senseair S8 sensor. Project status as of December 18, 2026. Capabilities of other models and revisions may differ.

**Choose Local Air for local control and Home Assistant integration without tying the device to a manufacturer account.** If you value the vendor apps, remote access through the cloud, or stock over-the-air updates more, it is easier to keep SnowApp.

[English](../site/content/compare.md) · [Comparison in the Russian documentation](../site/content/ru/compare.md)

## What changes for the owner

| Task | Stock software | Local Air |
| --- | --- | --- |
| View readings and history | The CGS1 itself has cards and charts for 24 hours and 30 days | The same periods are available on the display and in a browser at a local address. Opening history does not require Home Assistant |
| Store readings at 15-minute intervals | **For 24 hours** (96 points) in the [verified copy of Snow.db](../station/examples/reference.rs). Daily minimums and maximums are available for 30 days | **Up to 31 days** (2,976 points) in a [separate SQLite database](../station/src/history/archive.rs). The monthly chart shows daily ranges, and individual measurements are available in JSON |
| Explore a chart | The device has history tabs and help about the readings | [Each tab](../site/content/interface.md) remembers the selected interval and scroll position. You can select a gap or open help and return to the same point |
| Understand the readings | There are scales, PM2.5 standards, and comfort help | The updated help shows the current value, thresholds, and a pointer. You can change the PM2.5 standard directly from help. Temperature and humidity are shown together on one diagram |
| Customize navigation | Swipes between the main pages and a quick menu | Three page transition effects, wraparound swiping, and remembering the home card. The [overview](../site/content/interface.md) has recordings of transitions and a menu with 15 tiles |
| Configure the device from a phone | [Qingping Home and Mi Home](https://www.qingping.co/air-monitor/) are provided, with regional restrictions | The [web panel](../panel/docs/WEB.md) works on the home network. You can change display, sensor, Wi-Fi, MQTT, and time settings and check diagnostics |
| Connect your own MQTT broker | There are [Private Access](https://developer.qingping.co/private/access-instructions) and [integrations for CGS1](https://github.com/mash2k3/qingping_cgs1). The tested device had a local broker profile | You can set the address and authentication on the display or in a browser. The manufacturer portal is not required |
| Add the device to Home Assistant | The vendor format requires a suitable handler or MQTT configuration in HA | In Local mode, you can enable Discovery for five sensors. Qingping mode keeps the format of existing subscriptions. Discovery is off in this mode |
| Respond to a sensor failure | Behavior depends on the integration | Local mode has separate availability for the device and for each channel. During warm-up, disconnection, or when a sample goes stale, numeric publishing stops |
| Choose a weather and time source | The stock app uses its own set of services | You can choose a [weather provider](../panel/README.md#weather-source), connect your own server, and set NTP addresses |
| Check status | The interface shows device and network information | [Diagnostics](../site/content/web.md) shows sensor status, power, free space, RAM, and software versions. You can verify file integrity |
| Keep data | The stock app maintains its own history | A JSON [backup of settings and history](../site/content/backup.md) lets you fill gaps while keeping existing records. You can separately download the stock startup file from the website over USB |
| Try it and restore the system | The device runs SnowApp | The [USB installer](../INSTALL.md) lets you try Local Air once. You can enable autostart after checking the display and readings |
| Update software | The manufacturer releases updates | After a one-time USB preparation, you can [install a signed package over Wi-Fi](OTA.md) with confirmation on the display and automatic rollback to the previous version if the trial run fails |

Offline measurements, sensor corrections, history, and MQTT are also available in the stock software. Details are collected in the [CGS1 feature matrix](../station/docs/MATRIX.md). The main difference with Local Air is that setting up and using these features on the home network does not depend on a cloud account.

For example, after an MQTT broker failure a week ago, you can [export a JSON backup](../site/content/backup.md) and view the saved CO₂ readings for that day at 15-minute intervals to assess the effect of ventilation. In the examined stock database, only the daily minimum and maximum would remain for that period.

## What we tested on the device

- [Network traffic](../station/docs/NETWORK.md#connections-after-removing-the-dashboard-december-17). During ten minutes of observation, 954 outgoing TCP packets went to the local MQTT broker, and another 14 packets were ARP replies. SnowApp and MiIO were not running. This is the result of one specific session. Enabled weather, city search, and time services may access the internet.
- [Broker restart](../station/docs/NETWORK.md#broker-restart-december-17). Eight seconds after the connection was lost, the collector reconnected. Home Assistant marked the device unavailable and then received fresh readings.
- [Recovery after power-off](../station/docs/APPLIANCE.md). In the tested scenario, history, settings, and autostart survived a power loss.

## Limitations

Local Air changes how user programs start and leaves the kernel, bootloader, and factory SnowApp file in place. The first installation requires a compatible device and USB access with root privileges. The build is a preview. Long-term testing and verification of the first installation on a clean device remain in the [plan](../PLAN.md).

Manufacturer integrations are disabled in standalone mode. The local web interface and MQTT run without encryption, so they are intended for a trusted network. Web access can be turned off. History opens through the web panel, and [MQTT](../station/docs/MQTT.md) transmits current measurements. Managing settings over MQTT is not implemented yet.

Web-based installation from scratch is not available yet. The website reads and verifies the startup file, and writing requires the USB installer. Browser communication was tested on a USB emulation. Wi-Fi updates have automated tests for signature verification, installation interruption, and rollback. A full-cycle test with a power cut on the CGS1 is still pending.
