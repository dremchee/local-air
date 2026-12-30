# CGS1 settings in the browser

On the standalone panel, open **Settings → Web interface**. The tile sits alone in the last row, below "Private cloud". Turn on "Wi-Fi access" and use the address shown on the display. Your computer or phone must be on the same network. The device accepts connections on the private IPv4 address of the wlan0 interface, port 80. Typing the IP in the browser without a port is enough.

The toggle is saved in `display.json` in the `web_enabled` field. In older profiles without this field, access is off by default. When the setting is on, after the panel starts, the server waits for a Wi-Fi connection and an assigned address. If the IP changes, it automatically restarts on the new address. This works in an installed version with web interface support. A trial build in RAM disappears on reboot.

## Language

The login page and settings use the language selected on the CGS1. When the language changes, an open tab updates its labels at the next status check, usually within five seconds. A background tab updates when you return to it. Entered values and the selected section are preserved.

All nine languages come from the [shared display dictionary](../src/locale/catalog.rs). The [list of browser keys](../src/web/i18n.rs) includes only the labels in use. The HTML is the same for all languages. Before starting the forms, the [browser](../web/main.ts) fetches translations and reference data with a separate `GET /api/locale` request, available before login. If the first request fails, the browser retries after 1, 2, and 4 seconds, then with increasing delays up to 30 seconds. When the language changes, the browser requests the new set from the same address.

## Logging in and out

1. Open the URL shown or scan the QR code. The server runs over plain HTTP without encryption, so the browser shows no warnings. Traffic with the device is not protected. A device on the same Wi-Fi network can see the login password, Wi-Fi and MQTT passwords, and weather keys. Open the interface only on a trusted home network.
2. Earlier builds ran over HTTPS with a self-signed certificate. The panel deletes its files `web-key.v1` and `web-cert.v1` when the server starts.
3. The initial username and password are `root` and `root`. While the password is the default, the CGS1 opens the "Web interface" page on login and shows the IP of the requesting device. Check the address and choose "Allow" or "Deny" within 45 seconds. Only one request can wait for confirmation. Others immediately get a 429 response. Five failed attempts from one IP trigger a one-minute lockout for that IP, and each subsequent lockout is twice as long, up to an hour. Other devices on the network can still log in during this time. The second and each later denied or unanswered request triggers the same lockout, so one device cannot keep covering the screen. If 64 failures accumulate from all addresses within 15 minutes, login is closed for a minute, and each time it happens again the pause doubles, up to 15 minutes. The last four addresses that logged in are exempt from this common pause until the panel restarts.
4. In Settings → Web access, set your own password between 10 characters and 128 bytes long. Changing the password ends all sessions. After that, on-screen confirmation is no longer required. Login credentials are separate from Linux and the broker. `/data/.local-air/web-login.v1` stores a random salt and the PBKDF2-HMAC-SHA256 result. Sessions live only in memory.
5. "Log out" ends this browser's session. Turning off access on the device or in the browser's "Web access" section ends all sessions and saves the disabled state. A session ends after 12 hours without requests and in any case 7 days after login. An open tab with live updates counts as active. After the server restarts, you will need to log in again.

When the page reloads, the login form stays hidden until the session is checked. With a valid session, the settings open immediately.

## Overview

The four tabs are Overview (`/overview`), History (`/history`), Display (`/screen`) and Settings (`/settings`). Signing in from the root opens Overview. Settings contains eight sections and the sign-out button. Use the sidebar on a desktop or the back arrow on a phone to return to the settings menu. Each section has its own address, such as `/sensors` and `/mqtt`. Old-style `/#mqtt` bookmarks redirect to `/mqtt`. The link is preserved across a new login.

Sensors has separate pages for home readings, PM2.5, offsets and calibration. Display & power keeps brightness and battery percentage on the first page, with links to screen savers, automatic screen off, navigation and units. The back arrow returns to the parent page. A dot beside a link marks unsaved edits. Apply and Cancel affect only the current page. Drafts survive navigation within the web app but not a reload.

The overview shows CO₂, PM2.5, tVOC, temperature, and humidity. Use the menu beside the main reading to choose which metric gets the large chart. This choice is saved only in the current browser. The 24-hour view compares the latest archive point with the one four intervals earlier. If either is missing, the hourly change is hidden. The panel applies saved offsets, units, and the PM2.5 standard, as on the CGS1 display. Choose 24 hours or 30 days to update all five charts. History aligns the same readings on one time axis. Each metric has its own vertical scale. Move the pointer across the bars to compare a single interval. The summary shows the minimum and maximum, plus the arithmetic mean of available 15-minute readings for the day. The monthly archive only stores daily ranges. Select a point on a chart to open the detailed history at that time, or click the reading to open the latest data. In the "About this metric" section, the rating scale remains below the chart. All windows close with the X button, a click on the backdrop, or the Esc key. In a confirmation window, this cancels the action.

- **24 hours**: 96 points at 15-minute intervals. In the detail window, bar color matches the reading's rating.
- **30 days**: each day shows the maximum at the top and the minimum at the bottom. Day boundaries and offsets are determined the same way as on the display.
- By default, the last interval with measurements is selected. Click the chart or swipe across it. For keyboard control, use Tab and the arrow keys, Home and End. A dot at the base of the chart marks a gap. Selecting such an interval shows "No data".

Overview shows the current outdoor temperature, city and AQI when available. Select the weather to open the cached forecast in the city’s local time. Swipe through the hours or use the arrows. The daily temperature bars share one scale. AQI ranges and UV appear when available. The location link opens the weather settings. Without a current report, the weather button goes straight to those settings. Daily charts follow individual readings. The shaded band in the 30-day view spans the daily minimum and maximum. Missing samples leave a gap.

The window and chart fade in smoothly on mouse click or tap. When reduced motion is enabled in the system, page transitions and window animations are disabled. The dashboard reads all five series from one authenticated archive snapshot at `/api/history/24h/all` or `/api/history/30d/all`. It refreshes at the next quarter hour. The detail window reuses the loaded series and can fetch the other period separately.

"Online" means the browser is connected to the panel. Each sensor's status is shown separately. If the connection is lost, readings are hidden, and the retry button resumes requests without reloading the settings. Local preview shows demo data.

## What you can change

- **MQTT**: readings publishing, address, port, suffix, broker account, Local or Qingping format, and Discovery. Local keeps the old `local-air/…` topics and the `local_air_…` client ID. When you change the address, port, or username, you must re-enter the password. For an anonymous broker, clear both fields. Turning on publishing requires confirming the address. Status comes from the local `/health`. Profile saving and broker confirmation of publishing are checked separately.
  If the service supports one-off reports, you can send readings manually while connected. The button works for an already saved profile.
- **Display** opens the screen saver gallery. Choose a face, edit its options, and tap the image to enlarge the local preview. The previews use the device time, current readings and available weather. The flip clocks share the LCD digit and hinge artwork. The Eyes grid (48×48, 60×60 by default, or 72×72) also sets the sleeping clock size. The Eyes clock colon dims every other second. Tap a face to fill the browser window. Day and Night switch preview brightness locally. Night skips the wait for the eyes to fall asleep when sleep is enabled. The full clock follows the configured delay and uses the same Roboto coverage masks, rounded cells and neighboring glow as the display. Reduced motion disables blinking, eye movement, animated digits, the second hand and the pulse of the colon. Opening a preview leaves the current screen saver selected. Back discards edits made in the preview. Choose **Apply** to set the screen saver, then **On device** to see it running on the monitor.
- **Settings → Display & power** (`/display`) controls brightness, battery percentage, sleep delays, the night schedule, swipe wrapping, transition effects, the PM2.5 standard and units. Screen saver edits and power edits have independent drafts. Saving one leaves the other pending.
- **Sensors** lets you choose which readings appear on the home screen and adjust offsets for all five sensors. Enable PM2.5, set the night interval and follow the screen schedule or choose a separate window. Fixed temperature and tVOC offsets are entered in °C and ppb. Humidity supports percentage points and relative percent. Offsets apply to the displayed values. When supported, you can switch automatic CO₂ calibration on or off. For manual CO₂ calibration or a tVOC reset, save pending changes and select **On device**. Start and confirm on the CGS1 screen. Local preview shows sample statuses only.
- **Language & time**: panel language, city, time zone, 12/24-hour format, automatic and manual clock. In normal mode, the time offset is applied on the display. If the service offers to restore the date after a power loss, first save the time zone, then send the date and time and confirm them on the device itself.
- **Wi-Fi**: scanning, selecting a saved network, entering a password, connecting to a hidden network, and deleting a saved profile. A scan from the browser runs in the background and keeps the CGS1 screen and backlight mode unchanged. The list is paged at eight networks per page. Selecting a network opens its card, and "Back" returns to the same list page. Changing networks may drop the connection. If the IP changed, open the new address shown on the device display.
- **System**: device and build info, sensor diagnostics, local file verification, and settings reset with confirmation. Open **System update** (`/system/update`) for release notes, update checks, signed uploads and file verification. The version in the header opens this page directly. **About** (`/system/about`) lists hardware, software, the author and the repository. Open Diagnostics (`/system/diagnostics`) to see the last minute of CPU usage, per-core load, memory and storage. Open Processes (`/system/diagnostics/processes`) for resident memory and CPU by task. Select a column heading to sort, then select it again to reverse the order. The first CPU percentage needs two samples. The browser requests resources once per second while visible. The device stops sampling within three seconds of the last request unless another browser or the local display is using diagnostics. The About table links to the firmware author's GitHub profile and the project repository. Available build IDs are shown separately for air-display and air-service. After a one-time USB setup, [signed-file updates, diagnostics, and backup of settings with history](../../docs/OTA.md) become available. To install or restore data, confirm the action on the device display. The "Verify files" button checks the integrity of the installed build. The [confirmed reset](../README.md#interrupted-settings-reset) forgets all saved Wi-Fi networks, clears MQTT and web credentials, disables web access and opens setup. History and sensor calibration are preserved. If power fails after confirmation is recorded, Local Air completes the reset at the next start.
- **Web access**: changing the password and turning off the web server, ending all sessions. Turning it on is available on the CGS1.

If settings changed on the device itself or are already open in an editor, close the editor and refresh the data before saving again.

All released collectors support the [Qingping format](../../station/docs/MQTT.md#qingping-format). Traffic between the browser and the CGS1 is unencrypted, and the CGS1 also connects to the MQTT broker without TLS.

The server is [built into the panel](../src/web/mod.rs). Handlers pass changes to the main loop queue, which uses the stock profile and checks previous values. The API does not return saved Wi-Fi and MQTT passwords, the internal token for sending readings, or file contents. The separate services on 18787 and 80 do not proxy each other. The web interface does not provide a console.

## How the interface works

The panel is written in Vue 3 and TypeScript. [App.vue](../web/App.vue) renders navigation and the active section. Each section lives in a separate [Vue component](../web/components) with a template, `<script setup lang="ts">`, and `<style scoped>` if needed. The shared theme is in [style.css](../web/style.css). Form drafts stay in memory when switching sections via `KeepAlive`. They are deleted on logout.

[Vue Router](../web/router.ts) uses browser history. When adding a section, register it in `mainPages`, [sections](../web/sections.ts) or [settings groups](../web/groups.ts) and in the [server's](../src/web/http.rs) page list. Only these pages receive HTML when opened directly. Requests to `/api/` are handled separately. [Response types](../web/types.ts) match the panel's JSON. [API](../web/api.ts) calls run sequentially.

### Building

On the developer machine, run `npm ci` in the `panel` folder. For development, run `make web-preview`, then `make web-dev` in a second terminal. Open [Vite](http://127.0.0.1:5173/overview). Component changes apply without restarting Rust. API and SSE requests go to the local demo on port 18080.

The `make web-build` command creates `panel/dist`. Only `index.html`, `app.js`, and `style.css` from the Vite build are included in the binary. In normal mode, [Cargo](../build.rs) runs Vite when sources change and uses a separate `dist` for each target. After `make web-build`, you can run `CGS_WEB_PREBUILT=1 cargo build --locked --offline` from `panel` without Node.js. In this mode, you must update `panel/dist` yourself after edits. The installer source archive uses the prebuilt `dist` by default. Node.js is not needed on the device.

The default `web-gzip` feature compresses the three static files at build time, including in prebuilt mode. The server sends gzip to clients that accept it and streams the original bytes to other clients. API replies, events and downloads are unchanged. Run `cargo test --locked -p air-display --lib web::` to check both HTTP paths against the Vite output. To test a build without compression, add `--no-default-features --features packed-art,packed-tzdb`.

### Loading indicators

While the session is being restored, the [start page](../web/index.html) hides the login form and settings. If the session check or settings load takes longer than 180 ms, an indicator appears. On error, the login form opens with a message.

[DataLoader](../web/components/DataLoader.vue) uses the same spinner and delay as the startup screen and busy buttons. Live readings, forecasts, chart details, MQTT status and system data each show it in the area awaiting a first response. While the dashboard fetches the archive, the selected period shows one indicator for all charts. Background refreshes keep existing readings visible. Empty responses and errors have separate messages.

For user actions, [station.ts](../web/station.ts) stores the operation name in `operation`. A button ties `aria-busy` to its own operation. For network scans, file verification, and MQTT sending, the indicator also tracks the task state on the device. Background status updates do not trigger the indicator. The delay is set by `--loader-delay` in [style.css](../web/style.css). With reduced motion enabled, three dots are shown instead of a spinner.

### Notifications

The [notification component](../web/toast.ts) accepts shared dictionary keys. Call `toast.success('SettingsSaved')` after saving. Success shows for 3 seconds, an `info` hint for 4, and a `warning` for 6. Hover or focus pauses the countdown. An `error` stays until dismissed. Up to three messages are visible at once. Repeating the same message resets its timer. Logging out clears the queue.

To read again, you can pass `{ action: 'Retry', onAction: () => readInfo(app) }` as the second argument. Settings writes are not retried automatically. On a conflict, the user can reload the settings after confirming that drafts will be lost. Field-specific errors appear next to the input.

### Data updates

[updates.ts](../web/updates.ts) opens one SSE stream for the visible section. MQTT uses `/api/events/status`, and Overview, History, Display and the Diagnostics page use `/api/events/samples`. The device checks the data every 5 seconds and sends only changed snapshots. When nothing changes, a `ping` arrives every 15 seconds. Switching sections, hiding the page, or logging out closes the connection.

The server checks the session for each snapshot and allows two streams next to its four handlers for ordinary requests. A connection [waits](../src/web/intake.rs) without a handler until its request has arrived, for at most 6 seconds, and one address can hold three handlers. A reply that its reader takes slower than 16 KB/s is cut off. If the connection drops or the server is busy, the browser reads only the matching `/api/status` or `/api/samples` every 15 seconds. The next time the section opens, it tries SSE again. Regular requests time out after 15 seconds, and login with LCD confirmation times out after one minute. Write requests are not retried automatically.

For Wi-Fi, file checks, and sending the MQTT report, the browser requests `/api/info` once per second until the operation finishes and the result is shown. The clocks in Display and Language & time update once per minute. Other forms have no persistent timer.

## Formatting and linting

After `npm ci`, the following commands are available in the `panel` folder.

| From the root | From panel | Action |
| --- | --- | --- |
| `make web-format` | `npm run format` | Oxfmt formats the sources and sorts imports |
| `make web-lint` | `npm run lint` | Oxlint checks TypeScript and Vue components |
| `make web-check` | `npm run check` | Checks formatting, linting, and types via vue-tsc |

The rules are in [.oxfmtrc.json](../.oxfmtrc.json) and [.oxlintrc.json](../.oxlintrc.json). The `npm run fix` command applies linter fixes and formats the code.

### Format on save in VS Code

Open `panel` and install the Oxc and Vue extensions from the [project recommendations](../.vscode/extensions.json). The [settings](../.vscode/settings.json) enable format on save.

## Local testing

Check the archive snapshot, direct routes, translations, session checks and display settings with `cargo test --locked --offline -p air-display --lib web::`. For the browser check, open the local demo at desktop and phone widths. Switch history periods, open a reading, and try all four faces. Leave a brightness edit pending, save an Eyes grid change, then go back to Display & power. The brightness edit should still be pending. Cancel it and reload to check that only the grid was saved.

From the panel directory, run `cargo run --locked --example web_preview` and open the [local demo](http://127.0.0.1:18080/). It uses a temporary profile, simulates confirmation on the display, and does not publish data. Do not enter real passwords in the demo. Press Ctrl+C to stop it. You can start a second demo alongside one that is already running on a different port: `CGS1_PREVIEW_PORT=18081`. To test language switching, set the `CGS1_PREVIEW_LOCALE_FILE` environment variable to the path of a text file containing the language code before starting. While it runs, change the code in that file, for example from `ru` to `en` or `zh-Hant`.

```sh
cargo test --locked
sh scripts/arm-cargo.sh build --release --locked
sh scripts/arm-cargo.sh test --release --locked --lib --no-run
```

To cross-compile ring, Zig from `../station/target/cross-tools/ziglang/zig` or the path in the ZIG variable is used. The `web::tests::` tests check translation completeness, language switching, login, rejection without confirmation, per-IP attempt limits, session lifetime, password changes, edit conflicts and broker data protection, module uploads, web access persistence, DHCP waiting, and disabling via the browser. The tests use a private temporary directory and loopback.

Assets are served from the binary. License notices for Vue and Vue Router are included in `app.js`. No external CDNs are used.
