# Ideas from Liudon for CGS1 widgets in the Nothing UI style

December 16, 2026 · first-generation CGS1 · stock version `4.1.8_0287`

**Recommendation**: build the first version of the theme on the existing `air-display` data. Liudon's approach to updating cards independently will be useful for connecting external widgets. There is no need to carry over the author's SnowApp build and network setup to offline mode.

We reviewed two articles, [the source at revision 9983674](https://github.com/liudon/qingping-cgs1-ai-quota-display/blob/9983674488d0674ba75003f788c44fd247a589a2/README.md), and our local code. We did not run Liudon's project on the device.

## How the author added a page

In the [first article](https://liudon.com/posts/qingping-cgs1-custom-qml-page/), Liudon cites the same firmware version. On his device, a separate QML process competed with SnowApp for the display. He also found no web page rendering engine in the stock Qt. So the author kept SnowApp along with its sensors, navigation, and settings.

1. In the app resources he found `MainPage.qml`. The `PathView` carousel takes pages from a model, and a `Loader` loads their content. The page indicator is already bound to the item count. An external page needs an `restore()` method, which the carousel calls after a swipe.
2. Inside SnowApp, the author left only a reference to the external `CustomView.qml`. To fit the modified resource into the original size, he removed the comments. According to his check, only `MainPage.qml` changed after unpacking again.
3. On a test run, Wi-Fi connected to the access point, but the device did not get an IP. The author attributes this to stopping the stock watchdog, which restarts the DHCP client. For diagnostics, it helps to check the access point connection, the address, and service reachability separately.

Our carousel patch (`dashboard/MainPage.diff`) already adds three external pages and checks for a loaded object before `restore()`. Hub.qml (`dashboard/install/hub/Hub.qml`) also checks the page's actual position in the carousel. A loaded neighboring page can remain visible to QML outside the display.

**A matching firmware version is not enough for installation.** [Liudon's script](https://github.com/liudon/qingping-cgs1-ai-quota-display/blob/9983674488d0674ba75003f788c44fd247a589a2/scripts/device.py) checks the hash of an already modified SnowApp and relies on its path to the external page. It places resources alternately in two directories and switches the loader. In [offline mode](../../station/docs/APPLIANCE.md), we already have a test panel and a rollback to the base version without stopping measurements.

## How the data display works

In the [second article](https://liudon.com/posts/qingping-cgs1-ai-quota-display/), a Mac collects Codex and OpenCode Go limits. In the described setup, the Mac publishes JSON to a VPS. The [repository](https://github.com/liudon/qingping-cgs1-ai-quota-display/blob/9983674488d0674ba75003f788c44fd247a589a2/README.md) also offers direct access over the local network. When the Mac is off, the VPS keeps serving the last file.

| Mechanism | What to consider in our project |
| --- | --- |
| The [collector](https://github.com/liudon/qingping-cgs1-ai-quota-display/blob/9983674488d0674ba75003f788c44fd247a589a2/service/main.py) stores the attempt time and the last success time separately for each source. After a restart, cached data is immediately marked stale. | Weather can go stale while room climate keeps updating. Show the age of each specific widget. |
| [Publishing](https://github.com/liudon/qingping-cgs1-ai-quota-display/blob/9983674488d0674ba75003f788c44fd247a589a2/service/publisher.py) selects allowed fields, checks the size, and replaces the whole file. | Send only display data to the panel. Keep connection settings and credentials at the source. |
| The [page](https://github.com/liudon/qingping-cgs1-ai-quota-display/blob/9983674488d0674ba75003f788c44fd247a589a2/qml/CustomView.qml) requests data when shown, prevents concurrent requests, and aborts a hung one after 8 seconds. Visible rows change independently of the network, three at a time. | On open, show available data immediately. On a hidden page, stop its animations. Readings collection and history recording continue. |
| [JSON validation](https://github.com/liudon/qingping-cgs1-ai-quota-display/blob/9983674488d0674ba75003f788c44fd247a589a2/qml/Quota.js) accounts for the format version, duplicate IDs, allowed values, and update deadlines. | Validate the external snapshot before display. If one independent source fails, the other cards keep their state. |

### Why an HTTP 200 response does not guarantee freshness

In the [default settings](https://github.com/liudon/qingping-cgs1-ai-quota-display/blob/9983674488d0674ba75003f788c44fd247a589a2/config.example.json), the collector polls sources every 60 seconds, the staleness threshold is 180 seconds, and the display reads JSON every 300 seconds. On the page itself, the read interval is added to the threshold. That gives **480 seconds** for the last successful record with status `ok` if the file stopped changing but is still available. A request error, a status change, or an expired limit window can mark the card earlier.

For example, the Mac stopped after publishing at 12:00. At 12:05, the display received the same file again. The last measurement time stayed at 12:00. Once the age exceeds eight minutes, the card should dim even if the network is working.

Our [local measurements](../../station/docs/SIMULATION.md) already account for the age of the last sample, and the dashboard service (`dashboard/services/homeassistant.ts`) stores weather and forecast separately. For external widgets, set a validity period per source. A successful load of the old JSON should not extend it. If the clock is not yet synchronized and the age is unknown, show "No fresh data".

## First display in Nothing UI style

The saved CMF theme (`dashboard/screens/Overview.qml`) already has a dark base, a round clock, dot-matrix digits, and a regular font for labels. [Examples from Nothing Playground](../../LINKS.md#nothing-ui) offer guidance for the next version. The proposed first display keeps the familiar device controls.

- **Main reading.** Large dot-matrix CO₂ digits, with the unit and a text rating next to them in a regular font. A bar or a row of dots duplicates the rating. Take thresholds and semantic colors from [quality.rs](../src/ui/quality.rs).
- **Four small tiles.** PM2.5, TVOC, temperature, and humidity. Tapping changes the main reading. For disabled PM2.5 and TVOC warm-up, show the corresponding status. Keep hiding an expired local measurement as before.
- **Screensaver.** A dot-matrix clock and a compact readings line. Do not change brightness bypassing the existing night mode. When the display is off, stop decorative animations.

The first version can be tested on a Mac with the same set of measurements as the stock design. The [rendering](../src/ui/mod.rs) and the [touch handler](../src/app/nav.rs) share a common `CARDS` grid. When the geometry changes, both parts must receive the same coordinates. When switching themes, check the [card cache](../src/ui/layers.rs) so that fragments of the previous design do not remain on the display.

### What to check in the prototype

1. Without a network, all local readings, history, and settings are available. Changing the design keeps the selected sensor and chart period.
2. When CO₂ goes from three digits to four, the unit does not shift past the edge. Long translations and statuses fit on the 720 × 720 display.
3. Swiping between pages does not trigger an accidental tile tap. Returning from history opens the same sensor.
4. Once external cards appear, reproduce a repeated old file, a timeout, a partial failure, and recovery. Local sensors and healthy external sources keep updating.
