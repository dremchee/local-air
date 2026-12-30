# air-display for Qingping CGS1

A 720 × 720 interface in Rust with egui 0.34.3 and egui_software_backend 0.0.3. Software rendering writes BGRA to memory. The [cache](src/ui/layers.rs) holds a single surface for a pair of swipeable pages, the menu, or the clock. A separate `air-service` process handles the sensors and SQLite. The interface reads readings through the local GET /v1/state. [Measurement archive](docs/COMPARE.md).

The CGS1 touchscreen uses the [Mali-400 renderer on OpenGL ES 2.0](docs/GPU.md). Run `make installer` from the project root. Software rendering remains available for offline previews and comparisons.

## Boot screen

When the standalone panel starts, after it receives station data and display access, a white LOCAL AIR label appears on the background of the main display `#131516`. The build renders the [SVG from FigCraft](assets/local-air.svg) at 204 × 48. The panel centers it on the 720 × 720 display. The compact logo appears before the fonts load. It holds for 640 ms, spreads over 1.04 seconds, then stays centered for 1.32 seconds. If initialization runs long, the first hold extends to preserve the motion. The LCD and desktop preview use the same [animation](src/ui/boot.rs) and reuse a single alpha mask. When the panel stops, it clears the logo from the software buffers, because GPU shutdown puts one of them back on the LCD. The panel confirms readiness only after it shows the working display or the setup wizard.

`make preview` shows the transition to the readings. To get only the `boot.png` frame, run `cargo run --release --locked --offline --bin air-display -- --boot-preview <new directory>` from the `panel` directory.

## Interactive preview on Mac

For the packaged app, see the [Mac simulator guide](https://dremchee.github.io/local-air/simulator). To run from source, install Make, Rust via rustup and Node.js with npm. From the repository root, run `cargo fetch --locked` and `npm ci --prefix panel` once. The [Makefile](../Makefile) offers these commands.

| Command | What it does |
|---|---|
| `make emulator` | Open the simulator and rebuild after changes to panel sources. A failed build leaves the old window running |
| `make preview` | Open the simulator once in Demo with the sidebar |
| `make preview-usb` | Open only the display using live readings and charts over USB, without the sidebar |
| `make preview-check` | On demo data, select temperature, open the summary and forecast, return to temperature, and check both history periods |
| `make preview-check USB=1` | Repeat the same gestures in the preview with CGS1 readings. Wait for a new temperature measurement while the weather display is open |
| `make web-preview` | The web panel on [localhost](http://127.0.0.1:18080/) with a temporary profile and simulated confirmation on the LCD. If the server is already running, just open the page |
| `make web-format` | Formatting of the web panel sources. For the [development tools](docs/WEB.md#formatting-and-linting), run `npm ci` in `panel` once |
| `make web-lint` | Vue and TypeScript checks with Oxlint |
| `make web-check` | Formatting, linting, and type checks without changes |

### Demo controls

Click the display to tap and drag to swipe or scroll. A translucent ring follows the gesture and fades on release. It appears only on the simulated touchscreen, including in Monitor mode. The device framebuffer and saved tour images stay unchanged.

- **Sensors** changes the value and state of each reading. In Demo, keys `1` through `5` select PM2.5, tVOC, CO₂, humidity and temperature in that order. Use `↑` and `↓` to change the value and `0` to remove or restore it.
- **Network** simulates Wi-Fi, MQTT, web access and update progress. **Device** controls power, battery, time, language and settings save failures.
- **Screens** at the bottom of each tab opens **Home**, **Power menu** (long press), **Screen saver**, **First setup**, **Screen off** (click to wake) and **USB install** (preview only).
- **Logs** shows panel messages and build errors. In Monitor mode, switch between the **Monitor** and **Simulator** logs.

### Monitor over USB

Use a data cable, a CGS1 running Local Air with [USB debugging](https://dremchee.github.io/local-air/install#stock-debug) enabled and `adb` on the Mac. Choose **Device → Monitor over USB → Connect**. The simulator reads the display profile, battery and measurements. Navigation and touchscreen settings stay local to the Mac. Check **Settings → About → Diagnostics → System** below **Screen test** for CPU, RAM and free space in `/data`. In **Processes**, tap CPU or RAM to sort by that column. Demo uses sample data for these pages.

If the device stops answering, the simulator shows **Device not connected** and searches in the background. **Waiting for readings** means the device has answered but the sensor data is still pending. The open page returns when readings resume. Use **Back to demo** while waiting or **Device → Disconnect** once connected. Close the display-only USB preview to stop polling.

Run `sh panel/scripts/preview-mac.sh --usb --month` to open the monthly CO₂ chart directly. The [USB preview](tools/desktop/src/usb.rs) reads `GET /v1/state` every two seconds through `adb -d shell` from address `127.0.0.1:18787` inside the CGS1. When a chart opens, the [history loader](src/app/history_loader.rs) requests the needed period through `GET /v1/history/display/24h` or `GET /v1/history/display/30d`. When the time crosses a quarter-hour mark, the open chart refreshes. Requests run in the background, and the data stays in the Mac's RAM.

If the connected station supplies daily extrema without `band_counts` or `daily_averages`, the preview reads a bounded copy of the history database into RAM over USB. It uses the station's display query with the original calendar and corrections. Locally calculated counts and averages are shown only when the resulting ranges and dates match the device reply. If the copy is unavailable, the chart still shows the extrema. To verify with a CGS1 containing CO₂ history, run `cargo test --manifest-path tools/desktop/Cargo.toml --release --locked --offline -- --ignored --exact usb::tests::usb_month_has_display_counts` from `panel`.

### Local projects and installed add-ons

Choose **Project → Open…** and select an existing project or an empty folder for a new one. **Running** and **Open on the display** refer to the local process and the Mac window, even after switching to Monitor. The **×** closes the project and clears it from startup. Files and installed copies stay in place.

Check **Device** for the add-ons installed on the CGS1. **Package to a file** saves a local `.addon` and **Connect to upload** only connects. Two explicit actions change the device. **Package and upload** [installs or updates the add-on](https://dremchee.github.io/local-air/addons#upload), and **Remove** in **Device** deletes it along with its settings and data.

### Running from source

The website, the device web interface and the Mac simulator use the same [dotted fan icon](../site/content/public/favicon.svg). The web interface embeds it in the page so it works offline. The [Mac icon script](scripts/simulator-icon.sh) creates `LocalAir.icns` with sizes from 16 to 1024 pixels.

The [preview script](scripts/preview-mac.sh) builds a separate [window](tools/desktop/src/main.rs) and opens `target/Local Air Preview.app`. Its window dependencies stay out of the CGS1 build. The `--watch` option (`make emulator`) runs until the window closes. Use the physical LCD for final checks of touch input, power and system actions.

Dragging with the left button held simulates finger movement. From the readings, a swipe right or the → key opens the summary, and a swipe left or ← opens the quick menu. Tapping the bars opens the history, and tapping the number opens an explanation. Esc returns to the readings.

The window uses a snapshot of a virtual day, history for that day, and a demo forecast for Moscow. The forecast date is shifted along with the simulated day. The other days of the monthly chart are empty. The simulated Wi-Fi and power controls leave the device unchanged. Locally running add-ons can access files and the network.

Settings are also isolated in the [web preview](examples/web_preview.rs). For development, run `make web-dev` alongside it and open [Vite](http://127.0.0.1:5173/overview).

To check navigation and both history periods without opening the window, run `make preview-check` from the repository root. It also tests the panel on the right of the window and builds a first add-on in an empty folder. `make check` leaves these tests out.

## Where to find the code

| Task | Files |
| --- | --- |
| Add a settings screen | [Editors](src/app/settings/), [pages](src/ui/settings/), [menu](src/ui/menu.rs), [navigation](src/app/nav.rs) |
| Change shared spacing, sizes, or toggles | [Grid and touch zones](src/app/settings/mod.rs), [shared elements](src/ui/widgets.rs) |
| Change Wi-Fi or MQTT screens | [Wi-Fi editor](src/app/wifi/), [MQTT editor](src/app/mqtt/) |
| Change network operations or MQTT profiles | [Wi-Fi service](../services/wifi/), [MQTT operations](src/app/mqtt.rs) |
| Change saved display settings | [Preferences](src/app/preferences.rs) |
| Change firmware updates, diagnostics, or backup and recovery | [Device services](src/services/), [installation flow](src/app/installation.rs) and its [worker](src/services/installation.rs) |
| Change web requests and authorization | [Web server](src/web/) |
| Fix charts or screensavers | [History](src/ui/history/), [screensavers](src/ui/savers/) |
| Change gestures, layouts, or translations | [Input](src/input/), [localization](src/locale/) |
| Check startup, backlight, and LCD output | [Device code](src/device/), [checks](scripts/), [frame comparison](docs/COMPARE.md) |

The renderer owns an [App](src/app/state.rs). [Navigation](src/app/nav.rs) holds the current page, return stack, gestures and scroll. History has its own period, cursor and zoom state. The application groups connectivity (Wi-Fi, web access and MQTT), maintenance, settings editors and sensor state. MQTT profile commits and status transitions belong to the MQTT state itself. For a section with its own state, the UI keeps presentation and input in `mod.rs` and `view.rs`. Shared application operations live in `app`, while hardware, update and database maintenance live in `services`. Web handlers check authorization and call the same operations. Run `cargo test --offline --locked --lib` from `panel` to check the services and both interfaces. Shared commands run from `panel`. For the device control commands below, the `station` directory is specified.

The [device event loop](src/device/panel/mod.rs) coordinates touch input, collector samples, system controls, background services, frame presentation and session supervision. The [system coordinator](src/device/panel/system.rs) handles power input, clock recovery, screen timing and the shared [preferences writer](src/device/preferences.rs) used by the LCD and web interface. The [backlight driver](src/device/panel/backlight.rs) reads ambient light and applies LCD brightness. The [frame clock](src/device/panel/frame.rs) schedules animations and idle wakeups. Startup and trial diagnostics are handled in their own modules. Run `cargo xtask arm-check` from the repository root to check the ARM device path. The host panel suite can be run with `cargo test --locked --offline -p air-display --lib --bins --tests`.

## Interface

The [main display](src/ui/mod.rs) shows CO₂ at startup. A swipe left opens the quick menu. When the time is set, a swipe right from the readings opens the [summary](src/ui/forecast/view.rs). A third dot appears at the top. In SnowApp, the summary sat between the readings and the menu. Here it is on the left so the menu still opens with a single gesture. Tapping the large number or unit opens an explanation, and tapping the bars opens the history. The arrow or a swipe right returns to the entry point. Without POA and PMV from the old service, the history icon and its touch zone move lower. Battery level comes from sysfs, and the time zone and clock format are selected in settings.

During the short preparation for the first sample, the card shows a dim zero. In the data, the value stays empty. On the small card, a spinner with a two-second period rotates next to the name, as in `AirDatasCard.qml`. The panel draws it over the saved background. The animation stops when switching to the menu or the screensaver, or when the display turns off.

During initialization, disconnection, an error, or when a reading is stale, dashes are shown. The [timer](src/app/measurements.rs) uses only the remaining time passed by the service. On the small card it sits next to the name, and on the large card it is in the status line. For example, on a startup recording with 604,583 ms remaining, `10:05` appears next to tVOC even if CO₂ is selected. When the visible second changes, the panel updates the cards or the open TVOC warm-up page.

The [panel](src/app/live.rs) tracks the age of each sensor's reading using a monotonic clock. The collector sets the freshness window, with a maximum of 6 seconds from the measurement. If the age is unknown, the panel hides the number. Regular main display updates wait for a swipe to finish. When the window expires, the panel immediately shows the last valid sample or a dash, even while a finger is held down. A repeated response does not extend the window. The screensaver updates, and a dimmed display stays off. Saved bars and the chart position do not change.

In [settings](src/ui/menu.rs) and vertical lists, content fades smoothly under the pinned header while scrolling. The [gradient](src/ui/widgets.rs) starts at the top edge. In the city picker, the search button stays above the list. A 20-pixel bottom margin appears after the last settings row.

### Screen transitions

On the Settings menu, tap the house in the top right to return to the selected reading. On nested screens, the gear in that corner opens the top of the Settings menu. The left arrow goes back one level. The shortcut stays hidden during setup and on screens that use that space for another action or status. Run `cargo test --locked --offline -p air-display --lib settings_shortcut` to check navigation and gesture handling.

A nested screen slides in from the right and exits to the right on return. This rule applies to the Back arrow, a swipe right, closing with a button, and returning after a service response. The keyboard slides up from the bottom and exits downward. In [navigation](src/app/nav.rs), the transition handler sets the direction. `step_back` is used to go back within a section, `go_back` to exit a section, and `reply_page` for a response outside touch handling. The position of the pressed button does not affect the direction.

### Action buttons

[Button](src/ui/widgets.rs) draws the label centered in the tap area. In dialogs with two buttons, the primary action is always on the right, and cancel or the secondary action is on the left. The primary action (Primary) uses graphite text on white, and the secondary action (Secondary) uses the settings row background. Reset (Destructive) is highlighted in coral. An unavailable action has gray text on a dark background. The screen handler determines availability and checks the press.

| Screen | Primary | Secondary |
| --- | --- | --- |
| Location | — | Reset city |
| System update | Check for updates over Wi-Fi | Confirm installation |
| Weather source with parameters | Check, then Save | Recheck after success |
| Private cloud, MQTT | Save | Refresh status, restore Wi-Fi, send readings, remove login and password, cancel |
| First power-on and Wi-Fi | Next, connect, enter password, retry, forget network on the right, OK | Skip, cancel, forget network when a retry button is present, retry when a new password button is present |
| Clock recovery | Next, set time, retry | — |
| Screensaver | — | Preview |
| Web interface access, TVOC warning | OK | Cancel access request |
| Reset settings or sensor, calibration | Continue, start | Cancel |

[Dialogs](src/ui/dialog.rs) use the dark display background and cached icon textures. When resetting settings, the "Continue" and "Reset" buttons occupy the same spot. To keep a double tap from triggering a reset, the device ignores right-button touches that start within the first 400 ms after switching to confirmation. "Cancel" is available immediately.

A row with an arrow opens the next screen. Its label is on the left. Selection rows, toggles, input keys, and icon buttons keep their own states.

### TVOC initialization

During TVOC warm-up with a saved calibration and during full initialization, the large card shows dashes, the remaining time, and an "i" button. The [help](src/ui/tvoc/view.rs) shows the base intervals and explains the 12-minute minimum on this device. Without a suitable calibration, initialization takes 4 hours. Readings appear after the first valid sample. The arrow or a swipe right closes the help.

If the device is running on battery and the warning has not yet been acknowledged, the readings page asks you to connect power. Connecting the cable leaves the dialog on the display. The "OK" button closes it and saves the acknowledgment to `display.json`. When initialization finishes, the dialog closes without acknowledgment. On first boot or when reading an old profile, `[sensors] tvoc_warning_enabled` from the stock file is taken into account. The original CGS1 copy has `0`, so the warning is already disabled. Resetting the panel settings returns it to its original enabled state. The stock file remains unchanged.

[Tests on Mac](src/ui/tvoc/tests.rs) check power, touches, settings restoration, help scrolling, and rendering in nine languages. Run them from the `panel` directory with `cargo test --release --locked --offline ui::tvoc`. The check does not require USB or restarting the sensors.

### Segmented toggles

Power, history period, offset sign, and offset type use a shared 660 × 80 pill with a radius of 24 and a sliding 324 × 68 highlight with a 6 inset. Both halves respond to touch across the full row height. To select, press and release within the same half. Selecting the current option again keeps the state. When pressing the other side, the [animation](src/input/motion.rs) continues from its current position. A full transition takes 180 ms. The offset toggles move independently, and the value is entered through the "Offset" row.

Use `--screen-preview` (power), `--system-preview` (offsets), and `--history-preview` (both periods for five sensors and, when available, two indices) for local checks. The `cargo test --locked --offline ui::segments` command checks colors in motion, rotation, touch zones, and label widths in nine languages.

### Home readings

**Settings → Sensors → Home screen** controls which cards appear on the readings page. The panel saves the hidden cards in `display.json` in the same order as `KEYS`. Profiles without this field show all five cards. At least one stays visible. Hiding a card has no effect on acquisition, history or screensavers.

Small cards fill two columns from left to right. A single card in the last row stays in the left column. Run `cargo test --locked --offline -p air-display --lib every_home_layout` to check placement and touch selection for all 31 combinations of visible sensors.

### TVOC warm-up in settings

The "Settings → Sensors → Sensor calibration → tVOC" section shows the [progress of the current warm-up](src/ui/tvoc/startup.rs). The bar accounts for time already elapsed, even if you open the page after the start. With zero time remaining and the `initializing` status, the panel waits for the baseline to be confirmed. You can leave the page and come back. Opening the page does not trigger a reset or change the calibration.

The [collector](../station/docs/STATION.md) passes the duration and the remaining time in milliseconds. For older builds without `startup_ms`, the panel uses 12 minutes for preparation and 4 hours for full initialization. After warm-up, the page returns to the procedure description with the reset button disabled.

To check on a Mac with the programs built and the panel's private resources in place, run the following commands from `panel`.

```sh
dir=$(mktemp -d)
../target/release/air-service --simulate --scenario restart --at-ms 360000 > "$dir/state.json"
../target/release/air-display --reset-preview "$dir/state.json" "$dir/frames"
```

The `$dir/frames/ResetTvoc.png` file shows a half-filled bar and 06:00 remaining.

### Sensor reset simulation

The "Sensor calibration" display shows the progress, countdown, and result of the [reset scenario](../station/docs/SIMULATION.md#sensor-reset). Confirmation and cancellation follow the scenario. The CO₂ recovery result remains visible after measurements resume. If saving the TVOC baseline fails, progress stays at 100% until a retry. Reset simulation is available only with `simulated=true` and `scenario=reset`. In production mode, the reset command is not sent.

From the `panel` directory, you can create a standalone HTML gallery with nine pairs of frames. The commands run local programs on a Mac. These frames also need the fonts and graphics from the backup. The file stays in the private directory.

```sh
(cd ../station && cargo build --release --locked --offline --bin air-service)
cargo build --release --locked --offline --bin air-display
sh ../tools/run.sh preview-resets
```

The [generator](../tools/display/src/gallery.rs) receives JSON from `air-service --simulate --scenario reset` and calls `air-display --reset-preview SNAPSHOT OUTPUT_DIR`. The program goes from the home display through the menu and saves `ResetCo2.png` and `ResetTvoc.png`. The output file is `private/sensor-reset.html`.

### Manual reset check in the simulator

The [reset_session example](examples/reset_session.rs) connects egui to the [controlled simulation](../station/docs/SIMULATION.md#manual-choice-in-the-dialog). Building on a Mac requires the same private resources as the other previews. The `reset-sim` feature is disabled by default. The panel on the device does not send reset commands.

The example goes from the home page through the quick menu to "Settings → Sensors → Sensor calibration". Each input line updates the state and saves the next 720 × 720 PNG to the specified folder. `tap X Y` taps a point on the display, and `wait MS` advances the virtual clock by the given number of milliseconds. While there is no input, time in the example stands still. The output contains graphics from the private copy.

From the `panel` directory, you can check cancellation, then start the CO₂ simulation and wait for the first new sample.

```sh
dir=$(mktemp -d "$PWD/target/reset-preview.XXXXXX")
cargo run --offline --locked --release --features reset-sim --example reset_session -- "$dir" ru <<'EOF'
tap 300 260
tap 360 660
tap 195 570
tap 360 660
tap 525 570
wait 150000
wait 150000
EOF
```

`002.png` shows the dialog, `003.png` the cancellation result, `006.png` a half-filled bar and 02:30, and `007.png` completion. For manual input, run the command without redirection into a new folder. For TVOC, press `tap 300 160` in the list. During initialization, `tap 60 60` returns to the list. You can open another sensor or go back to the first one. The confirmation takes up the whole display, and the "Cancel" button is on the left.

```sh
cargo test --release --offline --locked --features reset-sim --example reset_session
```

### Ratings and charts

The [scales](src/sensor.rs) were reconstructed from the AirEvalution tables in firmware 4.1.8_0287. Each card and chart uses a single rule. The raw value is compared before rounding, with the upper bound inclusive. For example, 1000 ppm CO₂ falls in the green band, and 1001 ppm in the yellow one. PM2.5 has two scales, and the initial choice is set by the standard field of the stock profile. On this device, 16385 corresponds to US and 16384 to CN. The Russian labels are adapted for the display.

1. Select a sensor and tap the bar icon to the right of the large number. For [derived readings](src/ui/history/indices.rs), tap the POA label on the CO₂ card or PMV on the temperature or humidity card. If the service passed both keys in `indices`, the charts are available even when the current value is `--`. With the old service, these links are hidden.
2. The "24 hours" tab shows 96 intervals of 15 minutes. "30 days" opens with seven days in view. A white outline marks the selected day. For CO₂, PM2.5 and tVOC, equal-height columns show the share of valid 15-minute readings in each color zone. Each capsule gets at least six pixels. The percentages and thresholds appear above the chart. Temperature, humidity and POA show daily extrema with a white dot at the mean. PMV bars show the daily mean relative to zero. The information screen includes the selected date and available sample count. On first opening each period, the latest available value is selected. Within a single chart, both tabs remember their zoom level, scroll position and selected interval, including gaps. Returning from the help keeps both positions. If data for the current quarter hour is already loaded and the calendar has not changed, switching does not trigger a new request.
3. Swipe across the [chart](src/ui/history/chart.rs) to scroll, and tap a bar to select it. Spread two fingers over the chart to enlarge the time scale around their midpoint. Pinch inward to fit all 96 intervals or all 30 days. In the Mac preview, position the cursor over the chart and use the same gesture on the trackpad. A gray dot marks a gap. The entire scale is scrollable, including intervals before the first and after the last measurement. Selecting a gap shows the date and a missing reading indicator. If the entire period is empty, a no-measurements message appears.
4. The "i" button opens help for each of the seven readings. Temperature and humidity share a [comfort chart](src/ui/history/comfort.rs). From the PM2.5 help, you can switch the US/CN standard and return to the selected point and period. The arrow returns to the previous display.

[Bar rendering](src/ui/history/plot.rs) uses the same buffer as the panel. When scrolling, the [layer](src/ui/layers.rs) keeps the header and the period switch. During animation, the switch is redrawn. [Measurements on CGS1](docs/COMPARE.md#history-scrolling) cover both periods.

In the new build, [history loading](src/app/history_loader.rs) runs in the background. Only one local request runs at a time. When the period, reading, or calendar boundaries change, the panel discards a late response. After an error, it waits two seconds before the next attempt for the same series. Leaving the page or entering sleep mode stops retries.

When the quarter hour or local date changes, the panel waits for the gesture and inertia to finish. If a past interval is selected, its position on the display is kept as long as the edges of the scale allow. If the interval has already moved past the left edge of the period, the selection stays on the earliest available interval. Selecting the rightmost interval follows the new time, even if it has no measurement yet.

The panel requests [series](src/ui/history/mod.rs) with [offsets as of the time of measurement](../station/docs/STATION.md#corrections-at-measurement-time). For the old service and the simulator, `/v1/history/24h` and `/v1/history/30d` remain. In this mode, the current offset is applied to the raw series. Updates happen on opening, on tab switch, and when the next quarter hour starts. Gaps are not filled. For PM2.5, only intervals with valid measurements after the sensor was turned on are shown. During TVOC warm-up, previously recorded measurements are available.

[Navigation](src/app/nav.rs) supports card selection and swiping left to quick settings. When you tap a small card, the [readings](src/ui/cards.rs) swap in place over 240 ms: the old values fade out while rising 12 pixels on the large card and 6 on the small ones, then the new ones rise into place, and the quality bars smoothly change color. The selected large card is saved in the profile, so after a restart the cards are in the same order. A settings reset returns CO₂. The gear opens the [settings menu](src/ui/menu.rs). They are grouped by purpose: display and navigation, language, time and location, measurements and sensors, connections, then update, reset, and device information. Scrollable lists and charts coast after a swipe and spring back at the edges. A tap stops the motion. The "Show battery percentage" toggle is under "Display". "Navigation" lets you choose the [effect](src/ui/effect.rs) for page transitions and swipes: slide, cover, or parallax. With cover and parallax, the right page always lies on top: going forward it slides over, going back it slides away, revealing the page below. The page below darkens to half brightness. With cover, it also shrinks to 90%, and with parallax, it shifts by a third of the travel. Without wraparound swipe, only the background is visible past the last display. Wraparound swipe is also enabled there: past the last main display, the display from the other end slides in following your finger. The default is slide without wraparound swipe. The display, navigation, offsets, standard, units, battery percentage, date and time, and language settings work. "About device" shows the app version, model, display parameters, processor, kernel version, sensor model and manufacturer. [Reset settings](src/app/reset.rs) restores the defaults, forgets all Wi-Fi networks, clears the MQTT and web credentials, disables web access and reopens setup. Measurement history and sensor calibration are preserved. Sensor reset is informational for now. PM2.5 control depends on the version of the running service. Actual control of sensors and networks is limited by the service's capabilities.

Standard settings rows use a [shared grid](src/app/settings/mod.rs) for rendering and touches. A row is 660 × 80 pixels, with side margins and inner padding of 30, a gap of 20, and a radius of 24. The background highlights actions and transitions. Statuses and toggles sit directly on the display background. The 108 × 60 toggle with a white knob 48 in diameter switches position over 200 ms.

Swipe up on a reading’s info page to see the rest of the description and its source. For PM2.5, tap the standard at the end of the description to change it.

From the temperature and humidity charts, "i" opens a [shared chart](src/ui/history/comfort.rs) modeled on TempRHAboutPage and TempRHTable from version 4.1.8_0287. The dot shows the current pair of measurements with offsets applied, even when viewing an older period. If either value is unavailable, the dot and the recommendation disappear. Returning keeps the selected chart and period.

The grid and legend markers come from the local copy via `sh ../tools/run.sh assets`. Switching °C/°F changes the labels and seasonal ranges, and the dot position stays the same. Branching on the humidity axis uses humidity, while the original QML uses the x coordinate in three conditions. The [recommendations](src/ui/history/advice.rs) reproduce the conditions reachable in the firmware. A contradictory label for dry air at 26.5–28 °C was fixed. Reading help uses the full Qingping descriptions with vertical scrolling under a fixed header.

### Forecast on test data

In the simulation, swipe right on the readings display. On the summary, tap the weather row or AQI to open the chart. Swiping moves the chart. In each chart, the "24 hours" and "15 days" periods remember their scroll position separately until you exit. When returning from the AQI help, the period and chart position are kept. If the forecast became shorter, the chart edge is clamped to the last available day. After data loss, both positions reset. Choosing a standard for indoor PM2.5 keeps the US AQI scale for the outdoor forecast.

Tap **i** on the AQI chart to open the [outdoor scale](src/ui/forecast/aqi.rs). The marker follows the current hour, even on the daily chart. The forecast line shows the first hour in a different [US AQI category](https://www.airnow.gov/aqi/aqi-basics/), or the next available hour if the category stays the same. Times follow the selected city. Without a current AQI, the page omits the marker and activity advice. The [activity guidance](https://www.airnow.gov/sites/default/files/2023-03/air-quality-guide-for-particle-pollution_0.pdf) describes air quality only.

The demo frame `aqi-about.png` shows 43 now and 56 at 14:00. Run `cargo test --locked --offline -p air-display --lib ui::forecast::aqi` to check category boundaries, gaps, midnight and the scale in all nine languages.

Reproducing from the `panel` directory requires the panel's local fonts. The commands create six state snapshots and 18 images in a new directory.

```sh
mkdir -p target
out=$(mktemp -d "$PWD/target/forecast.XXXXXX")
(cd ../station && cargo run --release --locked --offline --example forecast -- "$out/data")
cargo run --release --locked --offline -- --forecast-preview "$out/data" "$out/frames"
```

The scenario starts on December 16, 2026, at 12:00 MSK. The city, weather, UV, and outdoor AQI are set in the example. The display has a "Demo" label. The header, home summary, and three clock screensavers use a shared demo date, accounting for the time zone, manual offset, and 12/24-hour mode. The three clocks use the same validated weather and AQI as the summary, without a network request. Indoor history time continues counting from the start of the simulation. On network loss, a source error, an hour passing since the forecast was issued, or missing data for the city, the panel hides the previous values. At 13:10, an updated summary appears.

Demo mode is available only for snapshots with `simulated: true` and a `forecast` block. The example does not access the network or change the selected city, indoor measurements, or MQTT.

### City search

Open **Settings → Location → City**. Under the "Find city" row, you can choose one of 60 cities with known coordinates without a network connection. If no city is selected yet and the clock time zone matches a city from this list, the panel suggests it first. The choice is saved only when you tap it. For example, with Moscow time you can find Ryazan and select it instead of Moscow. "Date and time" still offers the full reference list of 81 time zones, including regions and combined names. Choosing a city for weather does not change the device clock.

To find Ryazan, tap "Find city", enter the name, and tap "Search". The [combined list](src/app/settings/location/online.rs) shows local matches first, then Open-Meteo results appear. The region and country help distinguish cities with the same name. The arrow in the results returns to the query. The selection is saved only after you tap a row. A city from the online search appears first in the list with a checkmark.

While a query with no local matches is running, the same [indicator](src/ui/widgets.rs) as in Wi-Fi spins in the center. If local matches are already visible, the indicator in the header keeps the rows available. The animation stops on a response, an error, or when you leave the page.

[Catalog search](src/app/settings/location/search.rs) understands the interface language and English and ignores case, separators, and diacritics. In Chinese interfaces, enter the name in English. Without a network connection, local results remain available.

Only the "Search" button sends the text and language to Open-Meteo. The search runs over HTTPS from the device, even when weather is disabled. A previously saved server profile on the Mac keeps using it until the source is changed. Up to ten network results with supported time zones are shown. The standalone demo is limited to the built-in list.

The [forecast calendar](src/app/forecast/clock.rs) uses the time zone of the selected city. For example, with the clock set to Moscow and weather set to Paris, the screensaver shows Moscow time, and the hourly forecast uses Paris time. The daylight saving transition hour and the day boundary are calculated separately for each forecast.

For cities from search, the panel accepts geographic keys from the built-in IANA database. The current build has 489 of them. For keys outside the clock menu, the panel parses the rules of the selected zone only and keeps one most recent set in memory. The server checks keys against the system IANA database on the Mac. When connected through the server, zones recognized by both sides are available. With a direct connection, the panel database is sufficient. The older panel `af147a0c` reads such a city as an empty selection.

For a named location, `display.json` stores the name, ID, forecast time zone, and coordinates. If a saved city has no coordinates, select it again in "Find city" to use a coordinate-based provider. "Reset city" keeps the weather source configured.

### Weather source

Open **Settings → Location → Weather source**. A checkmark marks the active source. On first launch with no profile and no old server address, Open-Meteo is selected. The panel starts requesting the forecast after a city is selected. A saved "Disabled" setting persists across reboots. If a provider needs a city, tapping the provider with no city selected opens the list with search. After you choose a city, the panel continues setting up that source. The back arrow in the city list cancels the selection. To switch the source to Open-Meteo, MET Norway, or wttr.in, tap the corresponding row. An indicator spins on the right during the check. The checkmark moves after a successful save. The summary immediately shows the received forecast without a new request. On error, the previous source stays active. To retry, tap the row again. The back arrow cancels the selection before the check completes.

#### Providers and access terms

Terms were verified on December 18, 2026. The table lists the capabilities of the current firmware. For the hourly chart, the panel takes 24 consecutive hours, and for the daily chart up to 15 local calendar dates starting today. Terms and quotas may change. For multiple devices sharing one key, account for total usage.

| Source | What Local Air shows | Free tier access and limits |
|---|---|---|
| Disabled | Outdoor weather is disabled. Manual city search remains available | No background weather requests |
| [Open-Meteo](https://open-meteo.com/en/terms) | 24 hours, up to 15 days, UV and US AQI when available | No key for non-commercial use. Fewer than 600 calls per minute, 5,000 per hour, and 10,000 per day. Weather and air quality are requested separately |
| [MET Norway](https://api.met.no/doc/TermsOfService) | 24 hours and [about 9 days](https://api.met.no/weatherapi/locationforecast/2.0/documentation), temperature and icons | No key. CC BY 4.0, attribution, client identification, and caching. Fewer than 20 requests per second in total per application |
| [wttr.in](https://github.com/chubin/wttr.in) | Current weather only and UV when available | No key. The public service may [throttle frequent requests](https://github.com/chubin/wttr.in/issues/1178). No guaranteed quota for the panel |
| [WeatherAPI.com](https://www.weatherapi.com/pricing) | Current weather only and UV when available | Personal key. 100,000 calls per month |
| [OpenWeather](https://openweathermap.org/price) | Current weather only via [Current Weather](https://openweathermap.org/api/current) | Personal key. 60 calls per minute and 1,000,000 per month on the free tier. No One Call subscription needed |
| [Visual Crossing](https://www.visualcrossing.com/resources/blog/how-do-i-get-free-weather-api-access/) | 24 hours, up to 15 days, UV when available | The firmware requires a personal key. 1,000 records per day. [A 15-day forecast for one location](https://www.visualcrossing.com/resources/documentation/weather-data/what-exactly-is-a-weather-record/) counts as one record. With billing enabled, usage over the quota may be charged |
| [Pirate Weather](https://pirateweather.net/) | 24 hours, [up to 8 days](https://docs.pirateweather.net/en/latest/API/data-blocks/), UV when available | [Personal key](https://pirate-weather.apiable.io/). 10,000 calls per month |
| Custom source | In the panel format, charts and forecast are available. For arbitrary JSON, current values at the specified paths are available | URL in the browser. Limits and terms are set by the server owner |

**How to choose.** For a forecast without registration, use Open-Meteo or MET Norway. If US AQI matters, choose Open-Meteo or a custom source that provides it. A dash means no data. The firmware does not substitute an estimate from another standard for US AQI.

**How the forecast is calculated.** [Response conversion](src/app/forecast/timeline.rs) uses the time zone of the selected city. MET Norway publishes hourly data points first, then six-hour ones. Temperature bounds on the chart are the minimum and maximum among the available points of the day. The first and last days may be incomplete. Icons use MET period codes, and for codes without a time of day, daytime is the interval from 06:00 to 18:00. Snow and rain take priority. Visual Crossing and Pirate Weather provide daily temperature bounds directly. The night icon comes from the forecast for local midnight if that hour is available.

**Updates.** With the default 30-minute interval and one request per update, this comes to 48 requests per day or 1,488 over 31 days. Settings checks, city changes, and retries on errors add requests. For MET Norway, the panel reuses the in-memory response for at least three hours, honors `Expires`, and sends `If-Modified-Since` on revalidation if `Last-Modified` is known. Missing US AQI or UV from MET Norway, Visual Crossing, and Pirate Weather does not trigger faster polling.

**Terms of use.** The summary and charts show the source name on one line, and on charts it has the caption "Weather source" below it. In the chart header, they are aligned to the right margin or to the AQI help button, tapping them opens the weather source settings, and "Back" returns to the chart. MET Norway data is distributed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). For OpenWeather, the [attribution](https://openweathermap.org/guide) "Weather data © OpenWeather" is displayed, and the data is distributed under ODbL. Visual Crossing also describes [anonymous access](https://www.visualcrossing.com/resources/documentation/weather-api/free-weather-api-no-key/) with a shared application quota and separate terms for distributed software. Local Air uses the option with the device owner's key.

#### Setting up a source

For WeatherAPI.com, OpenWeather, Visual Crossing, Pirate Weather, and a custom source, open "Web interface" on the device. Initial setup is done in the browser. After that, to switch to a saved profile, you can tap "Check" and "Save" on the device. Profiles of other providers are kept. If there is no city, network, or available source, a button below the message on the forecast display takes you to the relevant setting.

If weather previously came through the Mac, tap Open-Meteo in the list once, even if it already has a checkmark. Until you save, the previous configuration keeps working. A direct forecast requires internet access and the coordinates of the selected city. If an older entry has no coordinates, select the city again through search.

For both custom source formats, the panel requests the specified URL directly with GET. HTTPS requires a valid certificate. HTTP is allowed with a private IPv4 address or loopback. Limits are 512 bytes per address, 128 KiB per response, and 15 seconds per request. Redirects, a username and password in the address, and custom headers are not supported. For APIs with header-based authorization, use your own adapter. To get data for the selected city, use both placeholders `{lat}` and `{lon}` in the path or parameters, for example `http://192.168.1.25:8080/weather?lat={lat}&lon={lon}`. An address without placeholders stays fixed.

**Browser setup.** Open the **Location** tab. There you select the city and weather source, as in the section of the same name on the device. All sources are available. Open-Meteo, MET Norway, wttr.in, and "Disabled" are checked and saved the same way as when tapped on the device, and the device display does not switch. For WeatherAPI.com, OpenWeather, Visual Crossing, and Pirate Weather, enter the API key for the corresponding service. Weather is requested for the city in the "City" field above on the same page. For a custom source, enter the URL. If the server returns the forecast in the panel format, leave the field paths empty. For other JSON, specify the paths, and temperature is required. Click "Check and apply". A successful check saves and enables the source. On error, the previous source stays active. A saved key or URL is not returned to the browser. "Leave empty" is shown in its place. An empty field keeps the previous value, and a new value replaces it. While the LCD shows another source's display or a check is in progress, the browser gets a "busy" response.

Example custom server response

```json
{"city":"Ryazan","current":{"temperature":-3.6,"aqi":42,"uv":1,"code":71}}
```

For this response, specify `current.temperature` (required, °C), `current.aqi` (US AQI), `current.uv`, `current.code` (WMO weather code), and `city`. Leave unneeded fields empty. Each filled field requires a matching value in the response. Dot paths with array indexes and JSON Pointer are supported, for example `hours.0.temp` and `/hours/0/temp`. If the server does not return a name, you can enter a fixed label in the "City name" field, for example `=Ryazan`. An empty field gives the selected city's label with coordinate placeholders and a dash for a fixed URL. The time of retrieval serves as the update timestamp. The server is responsible for checking data freshness.

**Forecast in panel format.** Choose a city. Use the `GET /v1/forecast` response from the [server](../tools/forecast/src/provider.rs) as a base. For your own source, set `source` to `local_v1`, the status to `ready`, the time zone key in `city`, the issue time in UTC seconds in `issued_s`, and an optional `uv`. A point from online search needs a matching `place_id`. A regular key can include `place_name`. The `hourly` array holds 24 elements starting from the current UTC hour, each with `at_s`, `temp`, `sky`, and an optional `aqi`. `daily` holds 1 to 15 days starting today, with `at_s` at local noon, `low`, `high`, `day`, `night`, and an optional `aqi_min`, `aqi_max` pair. Icon values are listed in the [format description](src/app/forecast/data.rs). Temperatures are given in whole °C.

The profile is stored in `/data/.local-air/weather.json` with `0600` permissions. Saved URLs and API keys are hidden in the list and are not returned to the web form. The file stores them in plain text. If the file is missing, the panel reads the legacy address from `forecast.addr`. An explicit disable or a corrupted profile prevents fallback to the legacy address. In the USB preview, changes live in the Mac's memory until the window is closed. The standalone demo works without a network.

### Forecast via a local server

When Open-Meteo is selected in the list, the panel fetches the forecast directly, without a computer. If an old profile with a local server address remains, the device keeps polling that address until the source is changed. The [forecast server](../tools/forecast/src/provider.rs) on a computer on the same network fetches [weather and UV from Open-Meteo](https://open-meteo.com/en/docs) and [US AQI from CAMS ENSEMBLE via Open-Meteo](https://open-meteo.com/en/docs/air-quality-api) over HTTPS. The server sends Open-Meteo the coordinates of the selected point. For a city forecast, the city center is enough. The device address, room measurements, MQTT, and history are not included in the request. The service needs internet access. If it stops, the device keeps working with its local sensors.

To set the default city, the server accepts all 81 time zone keys. Coordinates are already set for Moscow (`Europe/Moscow`), New York (`America/New_York`), and Kathmandu (`Asia/Katmandu`). For the other 78 locations, pass `--coordinates` with latitude and longitude in degrees. The server validates the value ranges. The owner is responsible for matching coordinates to the city. The key must exactly match the panel key, for example Beijing needs `Asia/Shanghai`.

For Moscow, run **`make weather`** in the `Qingping CGS1` directory. The [Mac service](../tools/forecast/src/main.rs) learns the device's IPv4 address once over USB, picks the local interface by the route to it, and prints the server address. After startup, Wi-Fi is enough. If the device address is already known, USB is not needed.

```sh
make weather LOCAL_AIR_IP=192.168.1.40
```

This is an example of the **device** address. In the panel's Open-Meteo settings, enter the **computer** address shown at startup with port 18088, without `http://` or a path. The command does not change CGS1 settings. It accepts connections only from the specified IP. This does not replace authentication. Use a trusted local network. If the device IP changes, restart the server. If the computer address changes, update the address in the panel as well.

The server runs while the Mac is awake and the process is running. To stop it, press Ctrl+C. For another city with built-in coordinates, set `WEATHER_CITY`, for example `make weather WEATHER_CITY=Asia/Katmandu`. The option below, which runs `sh ../tools/run.sh weather --serve` directly, lets you set coordinates manually and does not restrict incoming connections to a single device.

Example launch on a computer for Adelaide

```sh
sh ../tools/run.sh weather --city Australia/Adelaide --coordinates -34.93 138.60 --serve 127.0.0.1:18088
```

For a city from the built-in list, the panel sends the time zone and coordinates in the `X-CGS1-City` header of the `GET /v1/forecast` request. The cache for this point is separate from the default city. For a result from online search, the panel sends an identifier. The server validates it before returning the forecast. Selecting a city does not require changing server settings.

For a custom default location, supply its time zone, name, latitude and longitude together.

```sh
make weather WEATHER_CITY=Europe/Moscow WEATHER_NAME='Ryazan' WEATHER_COORDINATES='54.62696 39.70415'
```

Open-Meteo receives the coordinates. The name stays on the local network and appears on the summary. The device clock keeps its own setting. For the regular server, the same parameters are set via `--city Europe/Moscow --name Ryazan --coordinates 54.62696 39.70415`.

Named points use a separate `open_meteo_place_v1` format. The `city` key sets the forecast calendar, and `place_name` sets the label. These points require a panel that supports this format. The regular `make weather` command keeps the previous format for Moscow. Stop the previous server before changing the city. The panel will see the new forecast on the next request.

Check from the `panel` directory on a Mac without a device, with Rust and Cargo. Time zone rules are built into the utility. In the first terminal, start the server on loopback.

```sh
sh ../tools/run.sh weather --city Europe/Moscow --serve 127.0.0.1:18088
```

In the second terminal, prepare ten snapshots through the same [HTTP client](src/outdoor.rs) used in station mode. After the check, stop the server with Ctrl+C.

```sh
mkdir -p target
dir=$(mktemp -d "$PWD/target/outdoor.XXXXXX")
echo 127.0.0.1:18088 > "$dir/forecast.addr"
cargo run --release --locked --offline -- --outdoor-preview Europe/Moscow "$dir/forecast.addr" "$dir/frames"
sh ../tools/run.sh test forecast
```

The [full catalog check](../tools/forecast/src/smoke.rs) substitutes test responses and, for each city, starts the server on loopback and the real panel in preview mode. It verifies fetching the current forecast and rendering ten 720 × 720 PNGs per city, and does not require internet. An additional scenario requests Paris by identifier with Moscow as the default city. The `--out` option with a path to a new directory saves the frames for review.

```sh
cargo build --release --locked --offline
sh ../tools/run.sh check-forecast ../target/release/air-display
```

The server works over HTTP on a trusted local network. The catalog uses `GET /v1/forecast`, search calls `GET /v1/places?name=...&language=ru`, and for the selected result the panel requests `GET /v1/forecast?id=500096`. To connect to a local Open-Meteo server, the panel accepts RFC 1918 and loopback addresses, limits the request time to 20 seconds, and limits JSON to 12 KiB.

On the main summary, the date and time follow the device clock settings. [Summary availability](src/ui/forecast/home_tests.rs) is determined by the collector's original time. Choosing a date before 2020 or changing the zone at a year boundary does not hide the page. A manual offset alone does not restore a lost date. When the forecast is unavailable, tapping the weather or AQI area opens an explanation. When hourly data is available, a tap opens the corresponding chart. The arrow returns to the summary, and swiping left from the summary returns to the selected sensor. If the time is no longer reliable, the panel returns from the summary or its chart to the readings.

The forecast opens only from the summary. The three clock screensavers use spots from the original interface. The request runs in a separate thread. When the source is enabled, the service updates the forecast in the background, including when the display is off. Changing the city discards the previous forecast. When the panel detects that Wi-Fi is restored, it requests data the first time weather is shown. In the detailed forecast with direct Open-Meteo, a request is also made on opening if at least a minute has passed since the last successful response. Opening right after receiving data does not trigger another download.

The [next retry interval](src/outdoor/tests.rs) depends on the result of the panel's validation. On a timeout, error, city mismatch, or invalid data, the panel retries after 1, 2, 4, and then every 5 minutes. If Open-Meteo is missing only the current AQI or UV index, the available values stay on the display. The panel checks them again after 5 minutes. A zero value counts as a measurement. The full forecast refreshes 30 minutes after a successful download. An hour change alone does not shorten this interval if direct Open-Meteo data for the new hour already exists.

With a direct Open-Meteo connection, the panel keeps the forecast in RAM. Until the next update, including during a network error, it can show the next hour from the already received forecast. Temperature, icon, US AQI, and UV refer to the current hour. At midnight, the daily range also changes. This requires the same city, a matching hour, and the local date. If they are missing or another hour boundary has passed, the data is hidden. The forecast fetch time does not change in this case.

After the clock is set back, the server fetches the forecast again if the saved response's timestamp ends up in the future. The panel waits for the next response even after the clock catches up with the rejected timestamp. The server writes the download completion time in UTC seconds to `issued_s`. The weather model's issue time cannot be determined from this timestamp. The panel rejects late and future responses.

In stock firmware version 4.1.8_0287, the current weather timer in `LocationRunner` is set to 1,800,000 ms (30 minutes). The CGS1 log from December 12, 2026 shows `/daily/weatherNow` requests at 21:02:32, 21:32:32, and 22:02:32. There were additional requests after Wi-Fi was restored. The detailed forecast screen called `getWeatherForecast()` when opened with the network available.

The hourly forecast starts at the current UTC hour. For daily charts, the server groups samples by local date, including 23- and 25-hour days. Minimums and maximums are computed from the available temperature samples. Precipitation takes priority for the day and night icons. If all hours are light or all are dark, a dash is shown for the missing part of the day. Temperatures and AQI remain available. Outdoor US AQI is taken from the `us_aqi` field without recalculation from indoor PM2.5. The six ranges end at 50, 100, 150, 200, 300, and 500. The min/max pair requires all hours of the day. A dash means no data, and 0 is shown as a number. Real responses on December 16 returned 24 hours and 15 days of weather for all three cities. There were four full days of AQI for Moscow and Kathmandu and five for New York. Tested on a Mac, not yet tested on the LCD.

### Web interface

[Settings over Wi-Fi](docs/WEB.md) are available via the Web interface tile next to Private cloud. After web access is enabled, the panel automatically starts the server when connected to Wi-Fi, including after a reboot. The browser provides MQTT, display, sensors, language and region, Wi-Fi, system, and access control. Building for ARM now requires Zig for ring.

In the web panel, open Display and select a screen saver to see its settings. Eyes shares its grid size, clock, date, sleep, weather, reading and reaction options with the LCD. The analog and flip faces keep separate weather and sensor switches. Tap a face to enlarge its browser preview. Save and choose On device to preview it on the monitor. Run `cargo test --locked --offline -p air-display --lib web_saver` to check persistence, hidden readings and concurrent changes.

When the device has an address, the "Web interface" screen shows a QR code with a link to that address, centered below the toggle. You can scan it with a phone camera. The code is generated on the device by the [qrcodegen library](src/ui/web.rs): byte mode, error correction level L, versions 1–3. Any IPv4 address fits in version 2, which is a 25 × 25 grid. Dark modules of 7 px are drawn on a white background with a 4-module quiet zone. The image is cached per address and regenerated when the IP changes. Without an address, no QR code is shown and the text remains. The display no longer shows the SHA-256 certificate fingerprint.

### Local MQTT

In the new build, the editor path is **Settings → Private cloud → Local MQTT**. Open the quick menu by swiping left, tap the gear, and scroll to the end. "Private cloud" is to the right of "Web interface". On an older installed build, until it is updated, the editor is available as a separate tile on the right.

In "Private Cloud," you can see the connection status. "Refresh status" rereads the local `/health` and keeps the Wi-Fi connection. "MQTT details" shows the active client ID, port, and Discovery. "Local MQTT" opens the editor. The arrow in the editor discards the unsaved draft and returns to the status. Opening the section does not enable publishing by itself.

If the standalone panel detects a Wi-Fi loss or a missing address, [Restore Wi-Fi](../station/docs/NETWORK.md#recovery-from-private-cloud) appears in the second row. When tapped, the panel checks the network again. Once it gets an IPv4 address, it shows "Wi-Fi connected." The broker connection is checked separately in the first row. To choose a different network, open Wi-Fi in the quick menu.

When a local broker is connected, the [Send readings](../station/docs/MQTT.md#sending-readings-manually-from-the-display) button appears at the bottom. It republishes the current readings with the original measurement time. The panel waits for the broker to acknowledge. While sending is in progress and the result is shown, repeated taps are ignored. This feature requires updating the panel and the service together.

While the collector reads the profile for the first time, the panel shows "Applying…". If the file is corrupted or the broker address and port match the local HTTP service, "Error" appears with the explanation "Could not apply settings." The "No connection" status means the settings were accepted, but the broker connection is not yet confirmed. The [states](src/app/mqtt/status.rs) are shared across all MQTT displays.

Both editors use the [same profile commit](src/app/mqtt.rs). They reject a stale revision and preserve the saved file on a failed write. A pending directory flush can be retried without advancing the revision. Local HTTP ports 8787 and 18787 are reserved while MQTT publishing is enabled. Run `cargo test --offline --locked --lib mqtt` to check the editor, web requests, status, and report behavior.

After saving, the display immediately hides the send button. While the service still reports the previous settings version, "Private Cloud" shows "Applying…". The button returns after the profile is applied and the broker connection is confirmed. When MQTT is disabled, it stays hidden.

"Disk write not confirmed" means the service can already read the new profile, but the changes may be lost on power loss. Tap the checkmark again and leave the fields as they are. The panel will retry the directory sync without changing the profile or reconnecting. Check the connection status in "Private Cloud."

1. Enter the broker's private IPv4 address and port. The numeric address keypad has a dot. The value `127.0.0.1` means a broker on the device itself. The broker itself is not included in the app.
2. Specify the client ID suffix. For example, `office` produces the client `local_air_office`. Allowed: 1–24 characters from `a–z`, `0–9`, and `_`, except the `sim_` prefix.
3. If the broker requires authentication, enter a username and password. Changing the address or port clears both fields in the draft. Changing the username clears the password. The protocol has no TLS, so use it only on a trusted local network.
4. Open "MQTT format." In `local-air` mode, you can separately enable Home Assistant Discovery. Choose [Qingping](../station/docs/MQTT.md#qingping-format) if existing sensors in HA are subscribed to `qingping/<MAC>/up`. The arrow returns to the editor.
5. Enable MQTT. Tap the checkmark in the upper right, verify the address and client ID, and confirm saving. To exit without saving, tap the back arrow. To disable, turn off MQTT and save with the checkmark.

The [profile](../services/mqtt-profile/src/lib.rs) is stored separately from the display settings. Resetting settings removes it and disables MQTT. The [service](../station/docs/NETWORK.md#mqtt-profile) picks it up without a restart. The binary previously packaged in `/data/.local-air` and the current development session may have different versions. In development mode on December 15, the loaded versions of both components and opening the numeric keypad by finger were verified. The actual profile was left disabled. The connection to the home broker was not tested.

To preview the MQTT displays on a Mac, save the `/health` response to `health.json` and run `../target/release/air-display --mqtt-preview health.json target/mqtt-preview` with a new directory. It uses empty settings and simulated taps, and profile files are not opened.

### Local settings

The menu follows the stock `SettingMenu.qml` and uses embedded Lucide icons. The Qingping cloud items ("Qingping+," "Qingping IoT," "Automation") are removed because the device works without it. Local history opens from the readings display, the forecast from the summary, and MQTT is configured in "Private Cloud."

| Item | Action |
| --- | --- |
| System update | On an OTA-enabled installation, check the signed release channel, show an available version and confirm installation on the touchscreen. |
| Location | City selection for all weather sources with inertial scrolling and [unified search](#city-search). A stable identifier is saved in `display.json`, the selection is shown in the summary, and it is reset separately or together with the display settings. The time zone and clock are not changed. Geolocation is not used. Search works directly or through the selected local server. The [Weather source](#weather-source) row opens a list with scrolling, checking, and saving. The address and custom JSON fields are set in the browser |

To check on a Mac, run `../target/release/air-display --services-preview "$state" "$(mktemp -d target/services.XXXXXX)"`. Ten frames for each of nine languages, including system update, loading and MQTT profile error, keyboard, no matches, and search results. The examples use a test city and ID, and access to the broker and the real profile is not required.

### How to identify a build

The web panel shows the first eight characters of each program’s SHA-256. For the `air-service` collector and the main `air-display` panel, they are taken from the installed pair's manifest when the display starts. For the [trial panel](../station/docs/APPLIANCE.md#trial-display-update-without-stopping-sensors), the directory name of the running program is used. Different builds may share the same package number.

The web panel’s "Verify files" button [checks the full checksums](src/services/update.rs) in a background thread. If the startup manifest could not be read, the numbers appear after the first successful check. If another pair with a valid manifest is swapped in for the known pair during operation, the check fails and the reported IDs remain unchanged. A successful check does not schedule an update and does not confirm the release's authenticity.

To check on a Mac, build the panel and specify the [local copy of the bundle](../station/docs/APPLIANCE.md#checking-a-pair-without-the-device) directory. The command [starts the same local check](src/preview/bundle.rs) and saves both displays in the available languages. Only the program from the Mac is run. If verification fails, the command saves the frames and returns a nonzero exit code.

```sh
cargo build --release --locked --offline
out=$(mktemp -d "$PWD/target/version.XXXXXX")
../target/release/air-display --bundle-preview ../station/recordings/paired-AK1EgZ/bundle "$out"
```

### Diagnostics

Open "Settings → About device" and swipe up for the remaining rows. The title and Diagnostics button stay in place. Back from Diagnostics restores the position in About. Back from About restores the position in Settings.

Scroll past **Screen test** to **System**. The [resource monitor](src/services/resources.rs) samples the CGS1 once per second while the diagnostics list, system summary or process list is visible. The graph fills from the right over 60 seconds. RAM shows Linux `MemAvailable` when reported and explicitly shows `MemFree` on older kernels. The storage bar shows space available on `/data`. Both bars measure free capacity.

**Processes** shows the four cores and a scrollable list. Tap the CPU or RAM header to sort in descending order. CPU percentages use the total time across all cores. A dash means no valid interval yet. RAM is resident memory (RSS), so shared pages may appear in multiple rows. Only this view reads per-process counters and short names. The USB preview reads them from the monitor. The offline demo uses fixed examples. No process data is saved or sent to the web panel.

The [local service menu](src/ui/settings/about/diagnostics.rs) has five sensor rows and a display test. The list shows the same units and user offsets as the home page. Each sensor's details show the following data from the collector's current snapshot.

| Row | What it shows |
|---|---|
| State | Measuring, warming up, initializing, disabled, no data, or error |
| Before and after processing | The `raw` and `value` fields in collector units, before display conversion, to three decimal places. For TVOC this is ppb, for temperature °C |
| Reading age | The `age_ms` field at the time the snapshot was received. Updates together with the service data |
| Polls | Number of channel poll attempts according to the service |
| Consecutive errors | Counter of consecutive errors, reset on a successful read |

A dash means no data. During warm-up, when disabled, or when data goes stale, previous values are hidden. Zero in the counter is shown explicitly. The menu uses the panel's normal data stream. It does not open sensor ports, write settings, show keys or network identifiers, or send logs. Swipe up past Display test for the separate OEM recovery confirmation. A confirmed manual return deletes Local Air settings and measurement history after the collector and panel stop. Automatic recovery keeps this data.

In "Display test," you can check colors and swipe across the grid. The position of the last touch is shown in panel coordinates from 0 to 719. The crosshair is constrained to the grid. The back button responds to a separate tap. Exiting clears the marker.

To check without a device, run `cargo test --release --locked --offline --lib diagnostics`. The `--locale-preview` command from the build section also opens Diagnostics using the bottom button, all five cards, the display test, and the return. The output directory will contain eight `diagnostics-*.png` files per language.

### Debug log

Below "Display test" are the "Debug log" switch and the "Clear log" button. The stock firmware keeps writing about 2 MB of logs to flash every day, whatever its "Enable Debug Mode" switch says: in SnowApp that switch only stores a flag nothing reads. Local Air writes nothing until the log is turned on, and the switch stays on after a reboot. The [journal](../crates/journal/src/lib.rs) lives in `/data/.local-air/debug/`. The panel, the collector and the supervisor each write their own file (`panel.log`, `station.log`, `supervisor.log`). At 128 KiB a file replaces its single older copy, so the log never exceeds 768 KiB and the oldest records go first. Each record opens the file again, so "Clear log" works while the others keep writing. The switch keeps its state after clearing.

A record has the UTC time, the process, the module and a message. The log gets everything the programs print to standard error, the steps of a Wi-Fi join with the command, its outcome and duration, wpa_supplicant commands that fail or time out, `wifi.lock` waits, the supervisor's view of `wlan0` and its actions, broker connections and the end of a broker session, and changes of the time sync status. Commands are logged without values, so network names, keys and passwords never reach the log. The web panel shows the size under Diagnostics and downloads the log merged by time from all files with `GET /api/debug-log`. Nothing is uploaded anywhere.

Tests of the journal run from the repository root with `cargo test --offline --locked --manifest-path crates/journal/Cargo.toml`. They cover the time format, rotation within the limit, merging by time, clearing and the switch. On a Mac the switch is shown unavailable, because only the programs on the device have a journal directory. The `--locale-preview` command adds `diagnostics-bottom-*.png` with both rows.

### Interrupted settings reset

The LCD and web panel share the [reset code](src/app/reset.rs). The supervisor and display must both support the same reset format. Reset is unavailable while an OTA installation or trial could replace that pair.

After confirmation, the panel locks Wi-Fi, checks the target files and keeps their original bytes in RAM. It writes and syncs a private [64-byte record](src/app/reset/journal.rs), renames it to `.reset-v1` in the configuration directory and syncs the directory before changing any settings. The record contains a format identifier, the target PM2.5, CO₂ and TVOC run counters, and a SHA-256 checksum. It contains no credentials. Measurement history and sensor calibration data are outside the reset.

If saving fails, the panel tries to restore the previous files. The record is removed and the directory synced only after the reset or its rollback completes. As long as a valid record remains, the next Local Air start completes the confirmed reset, even after an interrupted rollback. The [supervisor](../station/src/supervisor/appliance/reset.rs) invokes the base panel before starting Wi-Fi or the collector. A restarted panel in a live session uses the Wi-Fi lock and leaves radio cleanup to the existing worker. A damaged record blocks startup without authorizing any deletion. The OEM firmware and older Local Air releases cannot perform this recovery.

Run `cargo test --offline --locked --lib app::reset` in `panel` for the [process interruption tests](src/app/reset/tests/power.rs). The tests terminate a child process at 15 points in the reset, 13 in recovery and one during rollback. An additional isolated Linux ARM64 check ran the real display binary with a test supervisor using the production recovery module. It verified parent checks, rejection of a damaged record, preservation of history and counters, Wi-Fi cleanup and a second boot with new settings. Physical loss of power during a flash write still needs a device test.

### First boot

The standalone panel opens the [setup wizard](src/app/guide.rs) when it has no `/data/.local-air/display.json`. Three dots indicate progress.

1. **Language** opens with English selected by default. All nine display languages are available with the stock Chinese font. Tap **Next** to continue.
2. **Wi-Fi** uses the regular [network list](src/app/wifi/mod.rs). The active network appears first with a check mark. Tap **Next** to keep it. Other saved networks in range appear above new networks and reuse their credentials when selected. A successful connection advances to location. **Skip** works during scanning, in read-only mode and after a scan error. Once a connection attempt begins, wait for the result. A failed connection can be retried or cancelled.
3. **Location** keeps an existing Local Air city and clock zone. A manually selected Qingping city is preselected only when its English name and zone match the offline catalogue. Otherwise its name is prefilled for search. The device never treats a Qingping identifier as a GeoNames identifier. Choosing a different city selects its time zone when the clock supports it. Check or change the zone and tap **Done**, or tap **Skip** without a city. Automatic weather requests wait until setup finishes.

The panel [saves](src/device/preferences.rs) the language, city, clock and wizard state in the display profile. Wi-Fi credentials stay in the system network profiles. Until completion, the display profile contains `setup_pending: true`. A restart opens the language page with the saved choices. Completing setup removes the flag and opens indoor readings. Installation and subsequent restarts reuse the profile. A version 1 profile without the flag is considered configured. File corruption triggers a warning and disables overwriting. If saving fails, the readings remain available and a restart loads the last successfully written profile. The stock `setting.ini` is unchanged.

If writing is temporarily unavailable, the panel retries it without a new tap. The first delay is 5 seconds, and subsequent ones double up to 5 minutes. The latest changes after the finger is lifted are saved. When the stock shutdown is requested, the panel tries to save them immediately. If a settings reset fails and rollback succeeds, the panel waits for a new confirmation. When the collector reports PM2.5 readiness with a delay, the panel restores the saved value to the toggle.

If a temporary name remains after a power loss, the [panel](../crates/files/src/lib.rs) picks a free one and leaves the previous file in place. On a Mac, process ID reuse, a symbolic link in place of the temporary file, and the directory disappearing and returning were tested. For each of the nine languages, a restart after selecting a language and proceeding to the readings after skipping Wi-Fi or simulating a successful connection were tested.

The check from `panel` with programs built for Mac and ARM and a local `state.json` write is described below. The network driver is replaced with test responses. Frames are written to files in the device's RAM.

```sh
cargo test --release --locked --offline --lib app::guide
sh scripts/check-arm.sh "$state" 100 offline --guide
```

The comparison expects 8 base frames and 30 wizard frames. The wizard covers the three steps in nine languages, a failed scan and two screens with saved settings.

### Language

Swipe left → gear → scroll down → "Language" (globe). Each language's name is always written in that language. Tapping immediately switches the labels, date format, and weekday abbreviations. The arrow returns to the same position in the menu. English is the default, including for an old profile without the `locale` key.

[Typed keys](src/locale/mod.rs) and the [catalog](src/locale/catalog.rs) support `ru`, `en`, `de`, `fr`, `es`, `pt`, `it`, `zh-Hans`, `zh-Hant`. The profile stores the code. SSIDs, passwords, API data, SQLite, and MQTT are not translated. Units and the 12/24-hour format are chosen independently. The Chinese UI uses the stock file `/usr/lib/fonts/SourceHanSansCN-Regular.otf`. To render all languages on a Mac, copy it to `private/` with `adb -d pull /usr/lib/fonts/SourceHanSansCN-Regular.otf private/`. Without this file, the two Chinese variants are hidden. The file is not embedded in the program.

When adding a label, set its name and translation array in `src/locale/catalog.rs` in the order given in the file header. In the UI, use `locale.text(Key::AutoBrightness)`. Declaring a string creates a `Key` variant. The compiler checks the number of translations, and tests check substitutions and glyph coverage in the fonts. Network names are substituted after the template is translated.

### Keyboard

The [shared key background](src/ui/widgets.rs) for Wi-Fi, city search, MQTT, and corrections matches the settings row background (`#292C2E`, 6-pixel key radius). The delete key uses the same background and icon. A disabled confirm button dims only its label. The `keyboard_faces_share_the_settings_tile_color` test compares colors on rendered pages, including the numeric keypad with and without the decimal point.

A held key lights up gray. Active Shift and accent keys use dark glyphs on white. After release the highlight fades over 130 ms, even on a quick tap. For text keys, a large character appears above it. On the numeric keypad and with a hidden password, only the highlight remains. The character is entered on release over the same key. If the finger lands in a gap, the highlight turns off. You can return to the original key while the offset on each axis is less than 20 pixels. A larger offset or reaching the threshold cancels input. While the corrections keyboard slides in or closes, new touches do not reach hidden elements.

The power button cancels the current touch and hides a revealed password. When the display is off, the first touch only wakes the device. [Tests on Mac](src/ui/widgets.rs) check frames during hold, moving past the key edge, returning, cancel, and release.

The [layout](src/input/keyboard.rs) depends on the UI language. For Russian, German, French, Spanish, Portuguese, and Italian, tapping the current layout code next to the space bar toggles between it and English. For English and both Chinese locales, an English layout with a wide space bar is available. There is no Chinese input method yet. The last choice persists until the UI language changes or the app restarts.

Text input is available for the hidden network name, Wi-Fi password, city search and MQTT settings. Sizes are limited in UTF-8 bytes. Tap in the field to move the blinking caret, double-tap to select a word, tap a third time to select everything, or drag to select a range. Typing replaces the selection and backspace deletes it. A double tap on a masked password selects all of it, so the dots do not reveal where words end. Insertion and backspace work at character boundaries, including when a password is masked with dots. Shift applies to one character. Tap Shift again to cancel it. The WPA/WPA2 password and MQTT suffix use the ASCII keyboard. IP and port use a numeric keypad. When entering non-ASCII MQTT data, the display and collector must use a compatible version of the [profile](../services/mqtt-profile/src/lib.rs).

The Shift and delete keys fill the free space at the edges of the bottom letter row. The gap between keys is 8 pixels. Diacritic pages open with the "áé" button. German ß stays lowercase with Shift on because of font limitations. The `--locale-preview` command below shows the layouts on the network name entry display without connecting to Wi-Fi.

### Display transitions

When entering a display, leaving it, and moving between displays, the new display slides in from the right over 220 ms while the previous one exits to the left. The "Back" arrow and a right swipe move displays in the opposite direction. A [right swipe](src/app/nav.rs) longer than 100 pixels and at least three times wider than its height acts as the "Back" arrow on any display except the main pages. It does not trigger on scrolling charts, the brightness slider, the touch test, or keyboard displays, where sliding a finger off a key only cancels the press. Dialogs without an arrow close only with their own buttons. Swiping between main pages and the backlight shade keep their own motion. Keyboard displays, namely Wi-Fi name and password entry, city search, MQTT fields, and the corrections numeric keypad, do not slide sideways. They slide up from the bottom and exit downward. The [transitions module](src/ui/transition.rs) keeps the last shown frame and the new display rendered once, and in each frame of the slide it assembles pixel rows from them without an egui pass. The slide starts after the new display is rendered. Measurements are in [COMPARE.md](docs/COMPARE.md#screen-transitions).

If a section is opened from another display rather than the menu, for example via the button under an empty forecast, [navigation](src/app/nav.rs) stores the source display on the return stack. "Back" from the first display of the section returns there, otherwise to the usual parent section. Transitions within a section leave the stack untouched. The stack is cleared on the main pages.

### Swipe and scrolling

To measure without restarting the panel, there is the [scanout_intervals example](examples/scanout_intervals.rs). The ARM binary runs from the active session directory with one argument, the duration in seconds from 5 to 60. It only reads the DRM buffer ID and `panel.health`. The pair of numbers in a `flip` record gives the lower and upper bounds, in microseconds from start, of when a buffer change was detected. During long observer pauses, changes may be missed. This measurement does not account for the physical latency of the panel matrix.

The [swipe](src/app/nav.rs) between the summary, readings, and quick menu mirrors [Swiper Slide](https://swiperjs.com/swiper-api) behavior in Rust. The page follows the finger from 6 pixels. A gesture of up to and including 300 ms switches pages in the direction of motion if the offset reached 12 pixels. For longer gestures, the boundary is the center of the display. Past the outer edges, resistance grows with distance. A released edge eases back into place. A fast transition produces one bounce of up to 8 pixels. A new touch catches the animation from its current position. For the menu and charts, the motion start threshold is 8 pixels. A pause before release removes inertia.

The [panel](src/ui/layers.rs) keeps raster copies of the readings and one neighboring page. When the finger reverses direction, the panel swaps in the needed neighboring page. The [test](src/ui/forecast/home_tests.rs) compares content below the header pixel by pixel in both directions and when pulling past the left edge.

In the stock firmware, `Main/MainPage.qml` calls `restore()` in `Main/Views/Setting/SettingView.qml` after a page flip. When swiping with brightness expanded, the [panel](src/ui/layers.rs) replaces the right half of the shared surface. The slider is drawn in its original coordinates, and a free output buffer serves as scratch space. The [frame check](src/ui/mod.rs) on Mac compares both parts of the display and the fixed header at offsets of 60, 180, 360, and 540 pixels, reverse motion, and release. [Touch checks](src/app/nav.rs) cover swipe interception, cancel, navigating to full settings, and reading the shared profile after startup.

[Motion calculation](src/input/motion.rs) uses actual elapsed time. Both pages scroll as a single surface, while the header stays independent. New readings keep arriving during a swipe. The [display loop](src/device/panel/mod.rs) coalesces card updates and applies the latest snapshot after 90 ms of idle. The two DRM buffers are memory-mapped once. After filling the back buffer, the app requests a flip and waits for the completion event with a timeout. If the driver rejects the request, single-buffer mode remains with a 16.7 ms frame budget.

In `panel.health`, the `flips` field counts confirmed flips. `render_us` covers software rendering, `motion_us` also includes the copy into the buffer, and both counters are cumulative. In the `timing` log, intervals are measured between adjacent motion frames. The start of a new touch and a stationary hold without new frames are excluded. These are frame output intervals. The physical latency from touch to pixel brightness change was not measured.

On December 15, 2026, in build 8 on CGS1, a manual check of 65 motion series yielded 1361 intervals. Per-series medians were 16.805–16.815 ms, and the longest interval was 16.889 ms. The first full framebuffer reconciliation required 354 ms of reads in total. The maximum for one batch of eight rows was 5.075 ms.

### Date, time, and readings

The clock has no separate thread. The input and render loop reads the system time. The main display reacts to minute changes, and the analog screensaver shows seconds. The menu offers 81 time zones, 12/24-hour format, and manual setting. Automatic mode uses the Linux clock and [syncs it over the network](../station/docs/STATION.md#automatic-time-sync). The local time server from DHCP takes priority. If none is provided or it does not respond, the station queries public servers in turn: Cloudflare, pool.ntp.org, and the Cloudflare 162.159.200.123 address. In the web panel, the "Region" tab lets you set up to three custom time servers, including ones on the local network. The station then queries only those. The "Automatic" toggle disables network sync. A manual adjustment changes the displayed time and the night schedule. The OS clock and SQLite UTC timestamps stay unchanged.

Date, time, and the night schedule share a common [scroll mechanism](src/app/settings/datetime/wheel.rs). A fast swipe scrolls a few more rows, and holding before release kills inertia. A touch during motion stops the drum on the visible row. You can keep dragging from that point. The value changes in a draft until confirmed with the check mark.

In "Auto-off," the night start and end times are shown in the selected 12/24-hour format. In 12-hour mode, AM or PM is chosen on the left drum. As in the stock `QTimerSchedule.qml`, minutes from midnight are stored. The schedule can be edited with automatic sync on and even when the date is lost. While the time is unknown, the schedule does not trigger night mode.

In the time zone list, the first touch on a moving list stops scrolling. To select, tap the row again. The "Back" arrow works immediately. If the device loses the date during manual entry, the panel closes the editor and cancels the current touch so that releasing the finger does not toggle "Automatic."

After `upgrade-03`, the panel uses [IANA rules](src/app/settings/datetime/calendar.rs) from `jiff 0.2.38` and `jiff-tzdb 0.1.9` (2026e). The [Jiff macro](https://docs.rs/jiff/0.2.38/jiff/tz/macro.get.html) embeds the clock menu zones at build time. The remaining zones for [city search](#city-search) ship in the same binary in TZif format. The rules are updated together with the binary. Item order, their identifiers, and the `offset_min` value in saved profiles do not change. The current offset depends on the point in time. When the date is unavailable, the list keeps the reference offsets of the original menu.

The default `packed-tzdb` feature [packs city rules](src/app/tzdb/pack.rs) into independent zlib blocks of up to 16 KiB, sharing identical records between aliases. City search uses an exact name index. On a forecast cache miss the panel inflates one block, parses the selected zone and releases the buffer. The clock menu keeps its existing rules. Run `cargo test --locked --offline -p air-display --lib` to compare every name and TZif record with the original database and check offline city restoration. For a reference build with uncompressed time zones, use `--no-default-features --features packed-art,web-gzip`.

When clocks spring forward, manual entry shows a warning and hides confirmation for the nonexistent time. For a repeated hour, there is a choice of "Before change" or "After change." On opening, the corresponding current occurrence is preserved. The clock, night mode, screensavers, and [day boundaries for history](../station/docs/STATION.md#local-dates-on-charts) use a single table. On Mac, the Amsterdam transitions were verified from 01:59 to 03:00 in spring and from 02:59 to 02:00 in fall. The previous fixed-offset table differed from IANA in 8 entries on January 15, 2026, and in 30 on July 15.

The ARM panel in `target/calendar-arm` is 4,316,584 bytes. The difference from the intermediate fixed-offset build is 205,304 bytes, including transition handling, UI changes, and the history protocol. A second copy of the rules in the collector is not needed.

### Corrections and units

In the [editor](src/app/settings/offset/mod.rs), the sign is selected separately from the magnitude. Temperature offsets can be entered as a difference in °C or °F. On save, a °F difference is divided by 1.8. Humidity supports percentage points and relative percent, and PM2.5 and CO₂ support a fixed value and percent. A new TVOC offset can only be entered in percent. A previously entered fixed TVOC offset is stored in ppb until it is deleted. After deleting it or saving zero, the next entry will be in percent.

If the absolute value of a legacy TVOC offset is less than 0.001 in the selected unit, the list, editor, and keypad show it in ppb. For example, with ppm selected, an offset of −0.075 ppb used to appear as "−0 ppm". When the digits are changed before leaving the editor, the unit stays the same. The main display and charts keep the selected units. Cancel, sign change, save, reopening the profile, and reset with zero were tested on Mac.

At startup, the standalone panel and the collector use [the same file and offset validation](../station/docs/STATION.md#corrections-at-measurement-time). If the file is corrupted, the panel shows a save error and leaves the file in place. If required fields are missing or invalid, readings are shown without offsets. Legacy offsets from `setting.ini` are imported only when no profile exists. An unsupported language specified in the profile does not invalidate valid offsets.

The [general rules](../core/offsets/src/lib.rs) preserve precision to thousandths. The stock firmware truncates the fractional part in some cases when applying offsets. Here the fractional part is kept. When a profile is created from `[sensors]`, a nonzero `percentage_offset_N` takes priority over `value_offset_N` for channels with a percent offset. An existing profile keeps its values. For compatibility with the previous panel, the TVOC percent is written to a separate `tvoc_percent_milli` field. An older version will see a zero TVOC offset and may lose this field when saving settings.

The card, help, and both charts use [the same formatting](src/app/settings/units.rs). In SnowApp 4.1.8_0287, the methods `AirData::getValueString` (0x123bc4) and `AirHandler::getValueString` (0x1a4918) pass the number to Qt after converting it to `float`. The panel reproduces this sequence. For example, CO₂ with an 800.5 ppm offset value shows as 801 ppm on the display. TVOC at 98.5 ppb is shown as 99 ppb or 0.098 ppm, because division in `float` yields a value slightly below 0.0985. When units are switched, conversion starts from the original offset-adjusted number. [Text rounding](src/app/measurements.rs) does not affect the scale color, SQLite writes, or MQTT publishing.

On Mac, the strings were checked against `QString::number` from Qt 5.15.19. The test covered 1,846,430 cases for five sensors with their supported units, including boundaries and negative values. No mismatches remain after the fix. The test covers output of a given number, and the method for computing the offset itself is described above. [Frame verification](src/ui/history/chart.rs) compares the card, help, day, and month views for 800 ppm with a +0.5 offset and 801 ppm without an offset. To replay boundary cases and compare frames without Qt, run `cargo test --release --locked --offline --lib sensor_text_matches_qt5` and `cargo test --release --locked --offline --lib half_unit_offset`.

On the TVOC chart in mg/m³, equal values at the 0.005 lower bound map to the same height. Color is determined using the original unit's scale before rounding. Switching units preserves the source data and the selected period.

Sensor offsets are applied only for display, before unit conversion and quality assessment. Supported units are °C and °F, ppb, ppm, and mg/m³ for tVOC, and CN and US scales for PM2.5. On a standalone CGS1, the PM2.5 toggle saves the selection to display.json. In the updated panel, "Starting sensor…" is shown at power-on until fresh data arrives. After confirmation, "Measuring" appears. Sensor errors and stale readings have separate labels.

### PM2.5 restart

When the sensor is turned off in "Settings → Sensors → PM2.5 sensor", the [card](src/ui/mod.rs) immediately hides the previous value. When it is turned back on, the large display shows a gray zero labeled "Measuring…", as in the stock UI. At that moment, Settings shows "Starting sensor…". The gray zero indicates waiting for the first sample. A measured zero is shown in the normal color and can be recorded in history.

If the sensor is quickly turned off and on, the panel waits for data from the [new run](../station/docs/APPLIANCE.md#pm25-restart). This requires both new programs. The old collector's response has no run number. Playback on Mac with two PM2.5 values from a history copy and a separate snapshot of the other sensors produced 72 frames in nine languages. This is a simulated toggle. Testing on the LCD is still needed.

In the standalone panel, the [time check](src/device/clock.rs) keeps counting on the monotonic clock when the system clock is reset. If the panel restarted during the failure, it can get the original timestamp from the running collector's state. The manual offset and time zone are applied after the time is selected. Archive and MQTT state are described in the [station time check](../station/docs/STATION.md#clock-failure-during-polling).

On a [cold start without a date](../station/docs/STATION.md#cold-start-without-a-date), the collector reports `clock_available=false`. The panel shows fresh measurements and `--:--`. Screensavers hide the date, and the night schedule is paused. The regular idle timer keeps running. When time is restored externally, the panel re-requests the open chart and applies the saved manual offset. Snapshots from earlier versions without this field remain compatible.

In the `target/time-arm` build, you can [restore the date from the panel](../station/docs/STATION.md#restoring-the-date-from-the-panel) without a network. If the station started without a date, open "Date and time", check the time zone, and select "Set date and time". The initial value shows the lower bound derived from the archive. Enter the current local time. Check the date and GMT offset before tapping "Set". The collector will change the Linux time and verify the result. After confirmation, the old display offset is reset. The collector will save the confirmed time to the hardware clock. If the write cannot be confirmed, the warning "Time may be wrong after reboot" appears.

### Wi-Fi

The [network indicator](../services/wifi/src/link.rs) uses the same scale as the network list. The thresholds for two, three, and four bars are −90, −80, and −60 dBm. While connecting, the bars change every 500 ms. An exclamation mark at the top and in the quick menu means a connection to the access point without a usable IPv4 address. Internet access is not checked. When signal strength is unknown, the connection icon is dimmed.

In standalone mode, the panel queries the local wpa_supplicant only for `STATUS` and, when an address is present, `SIGNAL_POLL` for the indicator. These requests run outside the render thread while the main display, "Private cloud", the Wi-Fi list, or network details are open. On failure, kernel data from sysfs and `/proc/net/wireless` is available. The indicator does not start a network scan or change the profile. The states were tested on Mac with a mocked socket and a 720 × 720 render, and the new version has not yet been tested on the LCD.

In the [network list](src/app/wifi/mod.rs) and an open dialog, the address updates without a rescan. If the connection to the access point is confirmed but no address has been obtained yet or DHCP is finishing network setup, the row shows "!" and the dialog shows "Waiting for IPv4 address". The [panel](../services/wifi/src/station.rs) takes the pending-lease marker into account during scanning, indicator updates, network selection, and [recovery from "Private cloud"](../station/docs/NETWORK.md#recovery-from-private-cloud). Without the marker, support for static addresses and the old service is preserved. On an explicit disconnect or network change, the previous access point's dialog shows "Not connected to this network". There is no internet access check. Binding status to a network requires the ID and name from the same `STATUS` response. Kernel data without a network name does not change list rows. A change of the active network under the finger cancels the row tap.

To rescan, pull the list down from the top and release. In the stock `PullToRefreshHandler.qml` and `QBusyIndicator.qml`, the loading row height is 80 pixels, the threshold is 160 pixels, and one indicator rotation takes two seconds. In egui, the list smoothly moves to the loading row in 150 ms, holds for the stock 100 ms pause after the response, and returns in 180 ms. On a short pull, the list returns without scanning. A touch during the return does not select a network. The `--locale-preview` command replays scanning, return, address loss and acquisition, and network disconnect in nine languages without accessing the adapter.

In the quick panel, tap the Wi-Fi icon. The list, hidden SSID entry, on-screen keyboard, and errors work through the development session's [asynchronous driver](../services/wifi/src/lib.rs). Open networks and WPA/WPA2-PSK are supported. Networks are stored in the stock `/data/etc/wifi/wpa_supplicant.conf`, as in the Qingping firmware, with 0600 permissions after the first write. The PSK grants network access, so the file must not be published. Preview mode uses a fictitious network. Tests with local sockets simulate connection, DHCP, and rollback. When the development session ends, the driver requests restoration of the previous network without waiting for an address. The [scan](examples/scan.rs) example checks scanning only and prints the number of networks without names. On a CGS1, nine networks were found in 1.4 s, and the connection and address matched before and after. An actual network switch still needs to be tested.

In the new [standalone panel](../station/docs/NETWORK.md#changing-the-network-from-the-display), a saved network remains available for automatic connection even if the access point appears later. On Mac with a mocked wpa_supplicant, scanning, manual connection, writing the selected network to the configuration, "Forget" for stock firmware networks, and preserving this choice on failure were tested. On the device, only scanning has been tested so far.

### Display, backlight, and sleep

- In the quick panel, tap the sun. Turn off "Auto" and move the slider. The bottom arrow collapses the panel. To go to the readings, you can swipe right directly outside the slider track. When you return to the quick menu, the three buttons are visible again. If a gesture starts on the slider, moving past its edge does not turn the page. Canceling the touch restores the previous level.
- In the menu, open "Display". The same controls, screensaver, and auto-off are available here. The [manual range](src/ui/settings/screen.rs) is 20–1000. In "Auto" mode, the slider shows the current level and does not accept input.
- The "Screensaver" section offers an interval of 1, 5, 10, 15, or 30 minutes or "Never". Choose [Eyes](src/ui/savers/eyes.rs), [an analog clock or a flip clock with or without readings](src/ui/savers/mod.rs). "Preview" opens the screensaver. All four [fade through black](src/app/settings/screen/fade.rs) on entry (460 ms) and on touch (300 ms). The first touch returns to the previous page. Power and night blanking bypass the transition.
- Open “Style” to choose a screensaver, then go back. The [Settings](src/app/settings/screen/options.rs) row below the selection appears only for Eyes, the analog clock and the flip clock with readings. The analog clock and flip clock with readings each remember their own weather and indoor sensor choices.
- Eyes keeps the local 12 or 24-hour clock in the center, weather on the left and indoor CO₂ on the right. The sensor icon and value with its unit sit on one line, level with the weather and in the same font. Each item can be hidden. The clock can also appear only for seven seconds on entry and after a light gesture. Choose a different indoor reading from the sensors visible on the home screen. The sensor icon uses a lighter tint of the home reading’s quality color. Missing values leave their spaces blank. The eyes sit 60 pixels lower while any header item is visible and return to the center when the header is empty.
- Open Eyes settings → Clock and turn on Date to show the local weekday and short date under the time. Date is off by default and follows the clock’s visibility. The time stays level with the weather and indoor reading when the date appears. When sleep is enabled and Clock is set to “Always”, open “Full screen” to choose how long the eyes must rest before the clock fills the grid. Choose 5, 15 (default) or 30 seconds, 1 minute or “Never”. The last option keeps the small clock above the sleeping eyes. A reaction restarts the delay. A light gesture or a significant change brings back the eyes. “On wake”, “Never” and an unavailable clock all keep the sleeping face. Run `cargo test --locked --offline -p air-display --lib` to check the saved preferences, date visibility, alignment and wake transitions.
- By default the eyes rest after one minute without a light gesture. Choose one, two or five minutes or “Never”. Shadow gestures and reactions to changes can be turned off separately. A significant change briefly opens the eyes without restarting the sleep timer. When the right reading is enabled, a changed indoor value replaces it for six seconds. The eyes look left for a new weather symbol or a 3 °C outdoor change, right for a change of 300 ppm CO₂, 15 µg/m³ PM2.5, 150 ppb TVOC, 2 °C indoors or 8 percentage points of humidity. Hidden readings are ignored. Glances are at least 20 seconds apart. Run `cargo test --locked --offline -p air-display --lib ui::savers` to check timing, readings and transitions.
- In Eyes settings, choose Grid size for both the eyes and the full-screen clock. Large (48×48), Medium (60×60) and Small (72×72) produce digits 240, 192 and 160 pixels tall respectively. The eyes keep their size and position. Profiles without a grid preference use Medium. The build samples Roboto Regular into 16-cell-high masks for the digits and colon. The clock uses the same cell brightness and glow as the eyes.
- Eyes draws monochrome eyes on a [fixed grid](src/ui/savers/eyes/grid.rs) of rounded squares at up to 30 fps. The right eye is slightly smaller. Each cell dims independently after a glance or blink. Run `cargo test -p air-display --lib ui::savers::eyes` to check trail timing, sleep, sensor reactions and header placement. The lids droop as CO₂ rises, squint with PM2.5 and glance sideways with TVOC. A drop in CO₂ from at least 1400 to 1000 ppm or less triggers a wink and a smile. Missing readings ease back to neutral.
- While Eyes is visible and shadow gestures are enabled, the panel samples ambient light about every 200 ms, even at manual brightness. The reference is the brightest level sustained for three samples in the last four seconds. A missing reading or a gap over 600 ms resets it.
- A dip of at least 15% for seven samples at a reference of 4 lx or more draws the eyes to the center. A dip of at least 25% and 2 lx for three samples triggers the centered greeting, even during a focus gesture. Each gesture has a six-second cooldown and a greeting also suppresses focus for six seconds.
- During Eyes, `panel.health` reports the reference in lux (`eyes_base`) and light-triggered gesture counts (`eyes_focus`, `eyes_winks`) once a reference is available. The counts reset on exit. Shadows cannot identify proximity or direction and never wake the screen.
- The API and backups use saver ID 3. The local profile stores `eyes: true` alongside the compatible flip clock ID 1 so older collectors can still read sensor offsets. Run `cargo test --locked --offline` in `panel` to check profile compatibility, light sampling, wake handling and the software and GPU render paths for all four transitions.
- In "Auto-off", mains and battery power are configured separately. Options are 5, 15, 30 minutes and "Never". In the "At night" section, set the start and end of the period by scrolling the hours and minutes, then confirm with the checkmark. During the night period, the display turns off after one minute of inactivity. The schedule uses the selected time zone. If the date is lost at night, the display stays off until a touch, a button press, a power source change, or the confirmed end of the [night period](../station/docs/LIFECYCLE.md#night-mode-and-power-source).
- A short press of the power button toggles the display. If the screensaver is visible, the button closes it and turns off the display. When the display is off, the backlight is set to 5 and a black frame is shown. The first touch only wakes the display. Sensor polling continues. Holding for 1.5 s opens the power menu. Powering off requires a separate confirmation and support from the running script.

In persistent mode, when the [charge below 10%](../station/docs/APPLIANCE.md#low-battery-shutdown) is confirmed, the collector receives a shutdown request without a button press. With the adapter connected, the power menu shows a charging mode hint, including at full charge. On the home page, the lightning bolt appears only while charging.

In the new version of the standalone panel, a single thread [waits for a touch, the power button, or a web interface request](src/input/idle.rs) until the next update. The web server wakes the loop on each new request, and one pass handles up to eight requests. The collector state is polled every 400 ms in a [separate thread](src/device/panel/station_poll.rs), so a slow response does not delay touches or rendering. Until the response arrives, the wait is shortened to 30 ms. The clock, backlight, timers, and button hold can shorten the wait. During animations, the normal frame rate applies. The clock has no separate thread.

To test on a computer, run `cargo run --release --locked --offline --example idle_replay`. The [example](examples/idle_replay.rs) simulates input through local sockets and counts loop iterations. The [measurements on CGS1](docs/COMPARE.md#load-with-the-display-off) cover the entire panel process.

In [development mode](#development-mode-on-the-lcd), hardware dimming runs in the [air-display](src/device/panel/backlight.rs) process. It reads the BH1721 once per second. The [brightness curve](src/app/settings/screen/auto_light.rs) and dimming step were reconstructed from ScreenAPI. Display settings are initially taken from `/data/etc/setting.ini`. When changed, they are saved to `/data/.local-air/display.json` via a temporary file, sync, and rename. Dragging the slider changes brightness immediately, and the write happens after release. A corrupted profile is not overwritten, and a message appears on the display. SnowApp parameters stay unchanged.

In a dev session, loss of external power still returns control to SnowApp. The battery timer is checked in model tests. An end-to-end discharge test requires a separate standalone run. On the clock, weather and outdoor AQI are available when a [local server is configured](#forecast-via-a-local-server). Unavailable outdoor readings are left blank or shown as dashes. Flip digits change over 400 ms, and the second hand moves over 100 ms.

### Comparison with the stock interface

For local comparison, Qt 5 rendered copies of the original QML from the 4.1.8_0287 firmware backup with test models and Russian labels. Frames for the right side were captured by the software renderer on ARM without LCD capture. Both sides use 720 × 720. The `private` folder holds local assets and is not part of the source code.

Commands for a fresh frame directory from `panel` after preparing assets and building

```sh
../target/release/air-display --screen-preview STATE.json private/new-screen
sh ../tools/run.sh compare-screen private/reference-screen private/new-screen private/compare.html
```

The first command replays transitions into settings and saves 14 frames. The second creates a standalone HTML page with nine pairs, including the available power tabs. It requires a local set of reference images. Snapshots do not verify physical presses, transitions, or backlight visibility.

Comparison with Qt 5 OpenGL showed that in the original, the power tabs have a border and the first row of timers starts at a height of 212 pixels. The new version uses a [shared segmented control](src/ui/segments.rs). The timer row stays on the shared grid with a top coordinate of 220.

The default `packed-art` feature turns editable SVGs from [assets](assets) into compressed textures at build time. Most icons are adapted from Lucide 1.94.0. The comment in each adapted SVG names its source icon. The [license notice](../tools/notices/lucide/LICENSE) is included in the release notices. The battery frame, chart markers, slider and key backgrounds use custom geometry. The [loader](src/ui/icons.rs) decompresses each icon at its native size on first use and caches a single texture. The painter can tint that texture. The [weather renderer](src/ui/forecast/sky.rs) caches each of the 11 [weather icons](assets/weather/) at the sizes used by the summary, clocks and forecast.

The [USB walkthrough](../site/.vitepress/theme/promo/SetupScreen.vue) shares the panel's quick controls, status icons, history button, arrows and installation icons. Keep filenames, dimensions and transparent padding when redrawing. The charge level and touch highlights are drawn separately. The network list and status bar share the open Wi-Fi icons. Locked networks have their own variants.

To add an icon, set pixel dimensions and `viewBox` in the SVG and convert text to outlines. Register the name via `svg!` in [icons.rs](src/ui/icons.rs), specify the expected size in the test, and add the file to the [export list](../tools/source.sh). The [build script](src/ui/icons/pack.rs) generates the texture automatically.

The CGS1 reads DIN Condensed from `/data/lib/DNC57.OTF` for readings and uses system Roboto for labels. Missing or unrecognized DIN files fall back to Roboto. The flip clock has its own condensed bold vector numerals. The build host renders the [original SVG artwork](assets/savers/README.md) with resvg for both desktop and device. Use `--no-default-features --features web-gzip,packed-tzdb` to compare against runtime SVG rendering with the same web assets. The `device-assets` feature selects the monitor’s fonts. Desktop builds embed D-DIN Condensed and Roboto from [assets/fonts](assets/fonts/README.md). The panel does not load any images from SnowApp.

## Rust in VS Code

Open `Qingping CGS1` as the project root folder. The [VS Code settings](../.vscode/settings.json) include five Cargo packages, including the preview and two shared libraries. To work only on the panel or the collector, you can open `panel` or `station` separately. If you open only the parent `homeassistant` directory, the nested folder settings do not apply.

When you save an `.rs` file, the rust-analyzer extension runs rustfmt on that file and checks the code with Clippy. Warnings appear in the "Problems" panel. The Rust version and components are set in [rust-toolchain.toml](../rust-toolchain.toml). The web panel uses [separate Oxc settings](docs/WEB.md#format-on-save-in-vs-code) when `panel` is opened.

## Building and testing without display capture

```sh
sh ../tools/run.sh assets
cargo build --release --locked
sh scripts/arm-cargo.sh build --release --locked
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
sh scripts/arm-cargo.sh clippy --release --locked --all-targets -- -D warnings
state=../station/recordings/20261215-153128.6bKsb1/state.json
../target/release/air-display --locale-preview "$state" "$(mktemp -d target/locales.XXXXXX)"
../target/release/air-display --system-preview "$state" "$(mktemp -d target/system.XXXXXX)"
../target/release/air-display "$state" "$(mktemp -d target/frames.XXXXXX)" 100 online
sh scripts/check-arm.sh "$state" 100 online --profile
sh scripts/check-arm.sh ../station/recordings/boot-cor3t444/20-state.json 37 offline
```

To test toggles and keyboards, the directory with `state.json` also needs `24h.json` and `30d.json`. First build a single version of the panel for Mac and ARM. The path to a separate ARM build can be set with the `ARM_DISPLAY` variable.

```sh
sh scripts/check-arm.sh "$state" 83 online --segments
```

With `--history`, 8 base frames are compared, plus two periods and the help screen for each metric, as well as the alternative PM2.5 standard. That is 24 frames total for five sensors, or 30 with PMV and POA. The `--segments` mode adds 9 frames and separately measures rendering of 160 frames without LCD output. The process on the device runs under the name `ui-preview` so that the display owner check by the name `air-display` stays unambiguous.

To repeat the check of seven charts against a saved Snow.db, choose a new export directory name. Run from `panel` with a CGS1 connected via USB. The check does not change the running panel.

```sh
(cd ../station && cargo run --release --locked --offline --example reference -- --export ../panel/target/indices-reference)
sh scripts/arm-cargo.sh build --release --locked --offline
ARM_DISPLAY=../target/armv7-unknown-linux-gnueabihf/release/air-display \
  sh scripts/check-arm.sh target/indices-reference/state.json 100 offline --history
```

Export requires the /v1/state JSON, a new directory, a charge from 0 to 100, and online or offline. The export creates eight PNGs. The [USB check](scripts/check-arm.sh) uses adb, Cargo, and ffmpeg when PNGs differ. The script verifies SHA-256 before launch, renders to tmpfs, compares frames, and deletes test files. For differences between processors, at most 100 differing color channels per frame are allowed, with a deviation of no more than 2 out of 255.

The --profile mode measures switches with and without pre-rendering in separate processes. On CGS1 on December 15, 2026, in two runs with full data, the time of the first programmatic switch dropped from 134–170 to 30–45 ms. Preparing five cards after the first frame took 419–445 ms. During this time, events may wait in the queue. Peak RSS was 18,308 KiB in both modes. These measurements do not include the LCD.

## Display before SnowApp

The `--boot-panel` mode for a [one-time probe with a Linux reboot](../station/docs/BOOT.md#display-trial) was removed on December 17, 2026, together with the probe script. On the device, the panel is launched only by the station supervisor in `--station-panel` mode, and the [process check](src/device/station_panel.rs) is described below.

## Standalone panel

The `--station-panel` mode installed on CGS1 works with a [Rust parent process](../station/docs/APPLIANCE.md). It saves display settings and supports charts, sleep, backlight control, and local MQTT control. PM2.5 can be controlled and Wi-Fi networks can be scanned. In the installed version, only scanning is available. In the source code, [network switching](../station/docs/NETWORK.md#changing-the-network-from-the-display) requires compatible service and panel versions and was tested in simulation. The state is checked from station via `sh ../tools/run.sh appliance verify`. The dev.sh commands below are intended for development while SnowApp is running.

## Development mode on the LCD

Run the commands from the `station` directory over USB, one at a time. The script builds `../target/armv7-unknown-linux-musleabihf/release/air-service` and `../target/armv7-unknown-linux-gnueabihf/release/air-display`. The display requires [glibc for Mali](docs/GPU.md).

| Command | Action |
| --- | --- |
| `sh scripts/dev/dev.sh start` | Build both programs for ARMv7, verify SHA-256, hand the sensors and display over to Rust, and wait for the readings to update |
| `sh scripts/dev/dev.sh start-battery` | Start a new [session with a single battery check](../station/docs/STATION.md#battery-test) for up to 600 seconds without the adapter |
| `sh scripts/dev/dev.sh report /tmp/air-dev.XXXXXX` | Read the log at the path returned by the launch, including after the session ends |
| `sh scripts/dev/dev.sh status` | Check that the measurement number changes on the display, and print readings, errors, and the touch counter |
| `sh scripts/dev/dev.sh check-update` | Check the new build, the API, and the active buffer without replacing the process |
| `sh scripts/dev/dev.sh reload` | Rebuild and replace only egui, keeping the current polling and warm-up |
| `sh scripts/dev/dev.sh check-screen` | Briefly change the actual brightness, verify that a separate test profile is saved, test blanking and waking with software events, and restore the previous level |
| `sh scripts/dev/dev.sh stop` | Save a SQLite checkpoint and wait for SnowApp to return with access to ttyS0 and the touchscreen |

Requirements: a prepared [station](../station/docs/STATION.md), external power, the display turned on, PM2.5 turned off, and at least two minutes of SnowApp uptime. After launch, you can close the terminal. In a normal launch, unplugging the cable ends the session if USB is the only power source.

The [launch script](../station/scripts/dev/dev.sh) uses a private directory in `/tmp`. The service polls the sensors every two seconds and writes history to `/data/.local-air/history.sqlite3`. The display receives data via `127.0.0.1:18787`. MQTT is off by default. Enabling it requires a separate [profile](#local-mqtt). After initialization, TVOC warms up for 12 minutes with a confirmed baseline, otherwise for up to four hours.

There is no time limit. An [independent process](../station/scripts/dev/co2-trial.sh) monitors the cycle numbers in `worker.health` and `panel.health`. If polling stops for 12 seconds, no new data frame appears for 14 seconds, either program exits, or external power is lost, control returns to the stock watchdog. To return after a reboot, the normal autostart is enough. SnowApp files, autostart, and the installed station binary are not replaced.

With `reload` and `check-update`, the script reads the state, history, and status from the device. A preview of 20 history frames and 9 MQTT frames runs on the Mac. On CGS1, SHA-256 verification and DRM state reading via `--scanout` are performed. With `check-update`, the run ends after temporary files are deleted. With `reload`, the running process replaces the executable via exec and opens the CO₂ home screen. A short pause in rendering is possible. The script waits for two different measurement numbers from the new version. The `generation` field increments on replacement. In dev mode, the program checks the active DRM buffer on each measurement and schedules a pixel comparison when the screen changes and every 15 seconds. During pauses, eight rows are checked per iteration. A new frame restarts the comparison so that all rows match a single frame. The number of successful comparisons is shown in `readbacks`. These checks cannot assess the physical backlight.

During the December 15 check, running the full ARM test suite in parallel with software rendering triggered `lowmemorykiller`. The kernel killed the tests, egui, and the Node.js process. The watchdog stopped the collector and restored SnowApp. After checking SQLite and restoring the dashboard service, both Rust processes were verified. Run full rendering on the Mac while the panel is running. On ARM, seven model and MQTT input tests were verified separately without initializing a second renderer.

On December 15, 2026, opening history and switching tabs by finger were verified on the CGS1. When the build was replaced, the generation changed from 0 to 1, and the service PID and its start time were preserved. During the check, the counter rose from 41 to 47 and the remaining TVOC warm-up time decreased by 11.54 s. The device did not reboot.

Manual termination and a frozen display can be tested on helper processes with the `sh scripts/dev/run-co2-trial.sh dev-stop` and `sh scripts/dev/run-co2-trial.sh dev-stall` commands. They do not stop the program running on the display.

## Two-minute LCD trial

The following commands are run from station. Both ARM builds, USB, power, a supported SnowApp with warm-up completed, and PM2.5 turned off are required. The first command checks the timer on dummy processes. The second stops the stock app, hands control to the local service and egui for 120 seconds, and automatically restores SnowApp. TVOC may need to warm up again for 12 minutes.

```sh
cd ../station
sh scripts/dev/run-co2-trial.sh panel-stall
sh scripts/dev/run-co2-trial.sh panel
```

[Supervision](../station/scripts/dev/co2-trial.sh) checks the original processes, power state, and data flow, and limits the duration. [Panel mode](src/device/panel/mod.rs) checks the control handoff and reads 127.0.0.1:18787 and [fts_ts input](src/input/touch.rs). It first tries to assign its own DRM/KMS buffer. If that is unavailable, fb0 is used, and reading it does not by itself guarantee visibility on the LCD.

On December 15, 2026, the controller switched from buffer 17 to 19. In 120 seconds, 60 snapshots and 73 frames were received. 240 values and states in SQLite were verified. 20 finger releases, card selection, and transitions between the home display and quick settings were recorded. The transition to the menu was confirmed in a software test. The median time to buffer write was 40.4 ms. Average UI load was 6.67% of a core, and peak RSS was 18 MiB. The stock app was restored by the trial timer. The icon filtering fix was then verified on 16 software-rendered frames on Mac and ARMv7. In development mode, the fixed frame was output via DRM to buffer 21. Visual assessment on the physical LCD is yet to be confirmed.
