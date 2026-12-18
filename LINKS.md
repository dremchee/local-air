# Qingping CGS1 resources

We tested a first-generation Qingping Air Monitor (CGS1) running Linux with stock firmware `4.1.8_0287`. [Project plan](PLAN.md).

## Board and Bluetooth

- [Inspecting our CGS1 over ADB](station/docs/BLUETOOTH.md): UART assignments, Bluetooth status, and the result of the startup attempt.
- [CGS1 teardown and P12 board photos](https://wiki.liutyi.info/display/CO2/Qingping%2BCGS1%2Binside) · [RTL8723DS-CG pinout](https://datasheet.lcsc.com/datasheet/pdf/c494e1c39d5f0a62747ce0c16bf5d494.pdf?productCode=C2762334#page=13).

## MQTT and Home Assistant on the CGS1

**In standalone mode**, the broker is configured on the device via "Settings → Private Cloud → Local MQTT". See the [on-display editor](panel/README.md#local-mqtt), the [local-air profile](station/docs/NETWORK.md#mqtt-profile), and [Home Assistant Discovery](station/docs/MQTT.md). No Qingping account is required for this.

**For the stock firmware**, three sources are useful.

- [dentra: local MQTT on the CGS1, in Russian](https://dentra.github.io/qingping-mqtt/). Initial binding via Qingping IoT and Private Access Config, a sample JSON for version `4.1.8_0267`, the `qingping/<MAC>/up` and `qingping/<MAC>/down` topics, and setting up sensors and the update interval in Home Assistant.
- [GreyEarl: enabling MQTT on the CGS1](https://github.com/mash2k3/qingping_cgs1/blob/main/enableMQTT.md). Covers contacting support and self-configuration through the Qingping portal. For the second method, the author lists `4.1.8_0267` as the minimum. This procedure has not been tested step by step on our device running `4.1.8_0287`.
- [mash2k3/qingping_cgs1](https://github.com/mash2k3/qingping_cgs1). A Home Assistant integration installed via HACS. It discovers messages published to `qingping/#`. Useful for comparing sensors, TVOC units, and offsets. In [Qingping mode](station/docs/MQTT.md#qingping-format), the service sends current readings to the stock topic. In `local-air` mode, it uses its own topics and its own Discovery.

## CGS1 interface and settings

[Qingping Air Monitor Reading and Menu Walk Through — Amazon Live](https://www.amazon.com/live/video/057e4673119945068cfeb3c9ea95925c). To compare with the [air-display screens](panel/README.md), watch the device on the right. The firmware version is not shown in the frames reviewed.

| Time | What is visible on the device |
| --- | --- |
| 00:19 | PM2.5 main screen, colored bars, TVOC warm-up countdown |
| 02:11 | Automation section with the list of platforms |
| 02:35 | Two-column Settings menu, position of the back button |
| 03:11 | Screensaver selection, start delay, and preview button |
| 03:24 | Flip clock with weather, date, and readings in the bottom row |

- [Liudon: a custom page in SnowApp](https://liudon.com/posts/qingping-cgs1-custom-qml-page/) (in Chinese). The author worked with a CGS1 on **4.1.8_0287**. Covers QML resources, the main screen, and page switching.
- [Liudon: a display driven by JSON data](https://liudon.com/posts/qingping-cgs1-ai-quota-display/) (in Chinese). An example external QML page with data collected by a Mac.

- [Liudon's source code](https://github.com/liudon/qingping-cgs1-ai-quota-display) and [comparison with our project](panel/docs/LIUDON.md). How page loading, card updates, and stale data handling work.

## Nothing UI

[Nothing Playground · Essential Apps](https://playground.nothing.tech/apps): a catalog of community widgets. References for a future Nothing UI-style CGS1 interface.

- [Air Quality · Ashutosh](https://playground.nothing.tech/detail/app/ITpaw5PJKZ50JbPy): the background level depends on air quality. On the CGS1, the indicator could be tied to the rating of a selected sensor.
- [Japanese Theme Clock · Rakshit](https://playground.nothing.tech/detail/app/rQekEc8aEAruoQVq): dot digits and a palette that changes with the time of day. An example for the screensaver.
- [Dot matrix animation · RAJARAJAN](https://playground.nothing.tech/detail/app/HGxn7jNl8LVDXUpu): an example of dot graphics for the calendar and short transitions.

## Other models for comparison

- **CGS2** · [Hackaday: local MQTT on the Air Monitor 2](https://hackaday.com/2026/01/04/modifying-a-qingping-air-quality-monitor-for-local-mqtt-access/). Covers Android and QingSnow2. Whether `settings.ini` edits apply to SnowApp on the CGS1 is unconfirmed.
- **CGDN1** · [noxend/qingping-cgdn1](https://github.com/noxend/qingping-cgdn1). Firmware for the Air Monitor Lite on ESP32. Of interest for our project: [displays as WebAssembly plugins](https://github.com/noxend/qingping-cgdn1/blob/main/plugins/README.md), the [web interface](https://github.com/noxend/qingping-cgdn1/blob/main/web/README.md), and [signed updates with rollback](https://github.com/noxend/qingping-cgdn1/blob/main/firmware/README.md).
