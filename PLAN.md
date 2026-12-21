# Qingping CGS1 — SnowApp replacement plan

December 19, 2026 · first-generation CGS1 · 4.1.8_0287

**Goal** — replace SnowApp with a standalone local app. Measurements, history, settings, and the display must work from a cold start without internet, Qingping and Xiaomi accounts, pairing, or cloud APIs. Home Assistant connects directly and remains optional.

**On the device** — [persistent build with Mali](station/docs/APPLIANCE.md#verified-on-the-device), panel `42b8877c`, collector `dbc7f6c9`, manifest `1162832e`. The CPU is used when the GPU is unavailable. [Battery measurements](panel/docs/GPU.md#results-for-december-18-2026) are complete. Both independent polling checks passed.

**In development** — [updates and recovery](docs/OTA.md), diagnostics, data backups, and preparation for a public release. The code for these features is not yet installed on the production CGS1.

**Firmware stability comes first.** Test full shutdown and boot from flash, extended operation without a Mac, history retention, timekeeping and reconnection.

The [target architecture](ARCHITECTURE.md) and [phased migration plan](docs/ARCHITECTURE-MIGRATION.md) describe the architectural work alongside the device and release tasks in this roadmap.

Completed items and details of earlier checks have moved to the [log](docs/HISTORY.md). Results of new checks are recorded in the section documents ([LIVE](station/docs/LIVE.md), [APPLIANCE](station/docs/APPLIANCE.md), [STATION](station/docs/STATION.md), [NETWORK](station/docs/NETWORK.md)), and only item closure is noted here.

## How to test

1. `cargo xtask check PACKAGE` and focused tests for routine development. `make check-all STAND=1` includes the host, ARM and Docker checks.
2. `make stand`, `make stand-runners` — virtual CGS1 for sensor and smoothness scenarios.
3. `make panel` — trial panel on the device until reboot, then `make verify`.
4. Enable automatic startup for the pair and check the history using the [instructions](tools/README.md#verifying-history-after-restarting-with-the-same-pair).

## Current stage

The table lists implemented features. Acceptance on a real device is tracked separately.

| # | Implementation | Before release |
| --- | --- | --- |
| 1 | [Signed pair update](docs/OTA.md) via the web panel, version check, and confirmation on the LCD | Test a regular update and re-login after restart on the CGS1 |
| 1a | [Online channel](docs/OTA.md#online-channel): opt-in daily check and "Check now" against `releases/latest`, download in the background, install only after LCD confirmation. Tags are built and signed in [GitHub Actions](.github/workflows/release.yml) with `sh tools/release.sh` | Publish a newer release and update a CGS1 on 2.4 GHz Wi-Fi from 0.2.2 without USB |
| 1b | Browser installer enables OTA right after keep with the pinned release key. Pages always serves the latest release and rebuilds after each one | Keep from the site at 50% charge or more, then check that the dispatcher starts after restart. A monitor kept without OTA still needs `ota-enable` over USB |
| 2 | Launch manager and automatic rollback, tests for interruptions during directory switches | Cut power on the test rig CGS1 and compare both versions, sensor state, and SQLite |
| 3 | Diagnostics in the "System" section — uptime, memory, storage, battery, renderer, and polling loop | Compare readings with the system under Mali and CPU, including without external power |
| 4 | Backup of settings and history to JSON, import that preserves existing quarter-hours | [Host tests](docs/OTA.md#backup) cover a full month and interrupted imports. Verify power loss, replay and a repeated import on a test CGS1 |
| 5 | [Interrupted settings reset](panel/README.md#interrupted-settings-reset) from the LCD or web panel | Cut power on a test CGS1 during reset and recovery. Verify initial setup, forgotten Wi-Fi, sensor run counters and unchanged history |

## Open tasks

### Public release and first installation

- [x] Prepare the [GitHub Actions build process](.github/workflows/pre-release.yml) and [VitePress documentation](site/README.md) separately from the device web panel.
- [ ] Run Actions from a clean clone, check both archives and the absence of private assets, and verify local package signing from the artifacts.
- [ ] Before opening the repository, review Git history, personal information, licenses, and dependency notices. Decide where the public key and its fingerprint are published.
- [ ] [Installation from the website via WebUSB](docs/RELEASE.md). The ADB interface is confirmed on the device. The browser wizard supports a trial and activation with a release plan signed in the release workflow. Simulated USB tests cover staging and confirmation. On a physical device, test browser selection, backup import, and comparison with the USB installer.
- [ ] Test the backup of the stock startup script, USB transfer with interruption, trial startup, confirmation, and return to SnowApp via the browser. Keep the desktop installer.

### Power, boot, and long-term operation

- [x] Power off the CGS1 and test a cold start with snapshots `--before-restart`, `--startup`, and `--after`. [Verified December 17](station/docs/APPLIANCE.md#verified-on-the-device) with a hard power cut: history, profiles, and autostart were preserved.
- [x] Normal shutdown via on-screen confirmation and cold start. [Verified December 17](station/docs/APPLIANCE.md#verified-on-the-device): ext4 closed cleanly, history and autostart were preserved.
- [ ] Test long-term operation without the Mac: overnight on the adapter, then compare history, memory, log, and clock.
- [ ] On the device, test shutdown at 9% charge and boot after connecting power. [Test rig passed December 17](station/docs/APPLIANCE.md#what-the-test-rig-covers).
- [ ] On the device, test the return to SnowApp when a test build is intentionally hung, and LCD freezes after such a return. Panel failure, return to the stock startup script, and the shutdown cycle [passed on the test rig](station/docs/APPLIANCE.md#what-the-test-rig-covers).
- [ ] After the next update, test the new sections on the CGS1, the battery after TVOC warm-up, the network, and normal shutdown.

### Independent sensor polling

- [x] On the CGS1, test stopping the collector and panel under supervision, PM2.5 session change, and clock changes. [Verified December 17](station/docs/LIVE.md#results-on-the-device). If the collector fails, automatic startup of the pair is disabled and the pair must be reinstalled.
- [x] Compare the display frame at a quarter-hour boundary. The [DRM buffer snapshot](station/docs/LIVE.md#results-on-the-device) at 11:46:52 matched the API on all five channels, and the API and SQLite matched at the 10:45–11:45 boundaries.

### Clock

- [ ] Test time sources, the time zone, and behavior on clock reset. Keep manual recovery when the date is lost.
- [ ] On the device, test that a successful sync is preserved when the panel is replaced. A network without WAN, DHCP option 42, and RTC failure [passed on the test rig](station/docs/APPLIANCE.md#what-the-test-rig-covers), and the date was preserved on the CGS1 after power removal.
- [ ] On the LCD, test zone changes, local midnight, and daylight saving transitions.

### Networking, MQTT and cloud services

- [x] In the new boot mode, exclude SnowApp, MiIO, and calls to manufacturer services while keeping Wi-Fi and DHCP. [Verified December 17](station/docs/NETWORK.md#no-connections-to-the-manufacturer): SnowApp, watchdog, and MiIO were not running, and over 10 minutes all outbound traffic went to the local MQTT.
- [ ] Test three modes: no network, local network with HA without WAN, and with internet. Criteria: readings and history after restart and no calls to the manufacturer, including direct IPs.
- [x] On the original network, test MQTT recovery without restart and compare readings with HA. Test publishing to the home broker with a separate identifier. [Verified December 17](station/docs/NETWORK.md#broker-restart): after a broker restart, the collector reconnected in 8 s, and HA receives `local_air_cgs1`. A broker on the CGS1 itself (N10) remains optional.
- [ ] On an isolated network, test manual MQTT sending from the LCD and that nothing is sent to the old address after a profile change.
- [ ] On the CGS1, test network storage in `wpa_supplicant.conf`: "Forget" for the stock network, selecting a saved network without a password, and the selected network after reboot.
- [ ] On the CGS1, test the Wi-Fi list refresh gesture, network and DNS changes, network loss at startup, and recovery without reboot. Separately, test the transition from "Refresh status" to "Restore Wi-Fi" when the access point is lost.

### Sensors and history

- [ ] Run a [synchronized 24-hour comparison](station/docs/LIVE.md#24-hour-reconciliation) with the stock interface: 96 consecutive quarter-hours.
- [ ] On the LCD, test quickly turning PM2.5 off and on, and compare the new sample with the API and the next quarter-hour in SQLite.
- [ ] On the CGS1, test carrying a correction across a quarter-hour boundary, undo, and reset.
- [ ] On the device, test [CO₂ and ABC calibration](station/docs/APPLIANCE.md#co2-calibration-and-abc): reading HR32, writing on fresh air, refusal above 1000 ppm. Only with the owner's consent.
- [ ] On the device, test the [TVOC reset](station/docs/APPLIANCE.md#tvoc-reset): `iaq_init` after 15 minutes and a new baseline after 4 hours.
- [ ] On the device, test the [PM2.5 night mode](station/docs/APPLIANCE.md#pm25-night-mode): activation once per quarter-hour, pause, and recovery after a failure.
- [ ] On the device, test sensor stabilization, the board register for PM2.5, physical recovery of the S8, and the baseline after a TVOC reset. Verify the K coefficient on other devices. Polling delays and hangs [passed on the test rig](station/docs/APPLIANCE.md#what-the-test-rig-covers).

### LCD interface

The features have already been tested on the Mac and still need confirmation on the device. Check the path from the home screen, readings, saving, and return.

- [ ] Live POA and PMV, scrolling of both history periods, both PM2.5 scales.
- [ ] Remaining TVOC time with CO₂ selected and after returning to the section.
- [ ] Inertia of the clock, date, and night schedule wheels, AM/PM in 12-hour mode. Exiting the night period, power source changes, and wake-up on battery.
- [ ] Weather: provider change, WeatherAPI.com and OpenWeather with keys, server loss, no requests when the feature is off, return to the request from search, and hour change without the screensaver.
- [ ] Swipe outside the slider of expanded brightness and the same level in the "Display" section.
- [ ] Icon quality, touch axes, and diagnostic grid coordinates.
- [ ] Embedded D-DIN Condensed digits on the LCD: large readings, weather clock, screensavers and history legends.
- [ ] Language selection and input in the MQTT draft with sleep and wake-up, exit without saving.
- [ ] First boot without a network on a clean installation without deleting the working profile.
- [ ] Frame intervals during swipes in boot mode, memory after long-term operation, and physical output latency.
- [ ] Continuous swipe and three page-turn effects, frame intervals during parallax.

### Installation and release

- [ ] On a separate CGS1 with factory 4.1.8_0287, test USB installation with empty history, `keep`, rollback, boot without USB, and recovery after interruption.
- [ ] Before release, choose a license and check the terms of dependencies and assets, including [drm-fourcc 2.2.0](https://github.com/dzfranklin/drm-fourcc-rs/tree/7b9f80060ffd4b35cd236437e65a17fb517d163c) without a license file, the OpenWeather logo, GeoNames coordinates, and embedded SVGs.

## Backlog

### 5. Add-ons without rebuilding the firmware

The [Local Air SDK](EXTENSIONS.md) lets developers extend the firmware without rebuilding it. [API 1](EXTENSIONS.md#what-works-today) covers declarative add-ons. [Lua and Canvas](docs/LUA-CANVAS.md) is API 2 for custom logic and drawing. It runs in the simulator only. An add-on failure must leave measurements, history and stock navigation available.

- [x] Move the panel to the [LCD UI kit](panel/docs/UI.md) without changing pixels: tokens in a separate crate, then components, then layout containers.
- [x] Implement API 1 screens, native settings, quick tiles, [Rooms](sdk/examples/rooms) and the Mac snapshot preview.
- [x] Implement the device loader, reload and web folder installation, update and removal.
- [x] Run the two-file [Lua gauge](sdk/README.md#write-the-screen-in-lua) in the simulator with a threshold, touch, live reload and errors with source lines.
- [ ] Rebuild Rooms in Lua with all five editors and both tiles, and reload two revisions in one session.
- [x] Check fonts and SVG rendering of a staged add-on before it replaces the installed one.
- [ ] Add offline disable, trial, rollback and backup. Verify the lifecycle on a CGS1 without restarting the panel or collector.
- [ ] Prototype fullscreen Canvas, gestures and Eyes. Measure ARM resource use and test worker isolation and recovery before enabling Lua on devices.
- [ ] Connect external JSON and Home Assistant through named read-only connections. Verify the two-room example with missing and stale inputs.
- [x] Start the [`lair` SDK tool](EXTENSIONS.md#working-today) in `sdk` with `new` and `check`.
- [x] Install, list and remove add-ons with `lair` over the web panel routes.
- [x] Replace the stock PNGs the panel embeds from `panel/private` with open graphics, so the desktop panel builds from a clean clone.
- [x] Turn the desktop panel into an add-on emulator: an add-on folder installed with reload on save, its problems on screen and controls for the readings.
- [x] Build the SDK as one folder with `make sdk` and open add-ons in its simulator with `lair dev`, without the firmware sources.
- [x] Add simulator controls for Wi-Fi, MQTT, web access, updates, battery, sensor faults, time and language, so every screen can be seen.
- [x] Pack add-ons into [`.lair` archives](EXTENSIONS.md#working-today) with checksums and install them with `lair` or from the web panel.
- [x] Install the open add-on on a CGS1 from the simulator window.
- [ ] Release the [SDK for users and agents](EXTENSIONS.md#sdk-for-users-and-ai-agents) with schemas, CLI, editor hints and examples. Test installation on one base build without firmware sources.
- [ ] Evaluate the [visual builder](panel/docs/SCREENS.md#visual-editor), a [Nothing UI theme](panel/docs/LIUDON.md#first-display-in-nothing-ui-style) and separate permissions for controlling Home Assistant devices.

### LCD UI kit

- [ ] Measure the height of a paragraph from its text instead of naming the number of lines. Taps need the same height, so the measurement has to reach touch handling, which has no fonts.
- [ ] Add one text field for Wi-Fi, MQTT and add-ons, with a cursor, selection and the on-screen keyboard, and one focused element per screen.
- [ ] Add accessibility: larger text, higher contrast and a description of each element.
- [ ] Move what a screen paints itself in a custom row together with the row. Until then only rows the kit paints can slide.

### 6. Custom Linux

- [ ] Decide whether a custom Linux image is needed after releasing the version for the stock system.

### Other ideas

- [ ] **Compare 24-hour history lines with the current bars.** Keep bars as the default for now. Prototype a line colored by reading zone for CO₂, PM2.5, tVOC, temperature, humidity and POA. Show individual 15-minute points when zoomed in and break the line at missing readings. Keep PMV bars relative to zero and the 30-day charts unchanged. Compare how easily users can spot peaks and select a reading at both zoom levels.
- [ ] **Compare Iced and egui on the CGS1** in a separate `air-display-iced` prototype (`iced_tiny_skia`, DRM/KMS, evdev). Reproduce the home screen, page turning, menu, toggle, and daily chart. Compare first frame, gesture latency, CPU, and RSS, and record them next to the [measurements](panel/docs/COMPARE.md).

## Backups and limitations

The factory backup contains a `/data` archive and images of seven partitions. Full NAND recovery has not been tested. A verified recovery method is required before modifying the kernel or bootloader. The backups contain confidential data: do not publish archives, tokens, or Wi-Fi settings.
