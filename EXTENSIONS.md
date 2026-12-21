# CGS1 extensions without rebuilding the firmware

Draft plan dated December 17, 2026. [Shared tasks](PLAN.md#5-extensions-without-rebuilding-the-firmware) · ["Rooms" example](panel/docs/SCREENS.md) · [Current API](API.md)

**Goal**: the owner downloads a ready-made extension or creates one themselves or with an AI agent. They see the result before installing, bind their own data sources, and enable the package on a running CGS1. An update only requires a new package. The monitor keeps measuring the air and recording history.

The firmware cannot load such packages yet. The format, commands, and operations below are proposals for development. The first deliverable will be a demo of two versions of the same extension in a single running panel.

## What changes in the base version

A one-time install of a version with the loader, rendering from display descriptions, permission management, and the package API will be required. All capabilities promised for SDK v1 are verified on a single base build. Developing the platform itself will require test builds.

| The owner wants to | What is needed after the base version ships |
| --- | --- |
| Change a label, layout, theme, or screensaver, or add a widget | Edit the project and upload its new version |
| Connect a different room to an already installed card | Change the binding on the device. The package itself stays the same |
| Add a service with supported HTTP JSON or a new calculation | A package with a source description or a handler for a supported runtime |
| Connect a service with a new protocol | An external adapter that serves supported data, or a platform update for built-in protocol support |
| Access a new hardware sensor, add a system permission, or a graphics primitive | A base software update, if it does not yet have the required capability |

Packaging a project on the computer collects the files and checksums. An extension author does not need the firmware sources, Rust, an ARM compiler, USB, or shell access to the CGS1. Installed local widgets keep working after the computer is turned off, without internet, and without Home Assistant.

## Extension contents

The unit of installation is a versioned package. A single package can contain one card, one integration without a display, or a complete set for a specific task.

| What the package provides | What the base version does |
| --- | --- |
| A display with a layout and transitions | Adds it to the carousel, handles gestures and back navigation |
| A widget with typed inputs and settings | Creates multiple instances, binds data to elements, and recalculates touch areas |
| An integration with descriptions of fields, units, and freshness period | Performs permitted requests and passes validated values to subscribers |
| Theme, icons, fonts, screensaver | Validates assets, applies styling, and honors sleep, brightness, and the night schedule |
| Event handler | Receives a data snapshot and an event, returns widget state changes and requests for permitted actions |

The proposed delivery format is a `.cgsx` archive. The source project remains a regular directory that can be edited and stored in Git. The package includes the files listed in the manifest and their checksums. Test data and snapshots stay on the computer by default.

```text
rooms/
  manifest.json          ID, versions, capabilities, permissions
  ui.json                displays, widgets, and source bindings
  assets/                assets in use
  fixtures/              test responses for preview
  tests/                 touch and failure scenarios
```

Example source `manifest.json` for the [two-room project](panel/docs/SCREENS.md#display-description). This package needs no scripts.

```json
{
  "id": "home.rooms",
  "name": "Rooms",
  "version": "1.0.0",
  "api": 1,
  "entry": "ui.json",
  "exports": {
    "screens": ["climate"],
    "widgets": ["room"]
  },
  "requires": ["ui.grid", "sensor.read", "history.open", "http.json"],
  "permissions": {
    "sensors": ["co2", "temperature", "humidity"],
    "connections": ["bedroom_sensor"],
    "actions": ["history.open"]
  }
}
```

- `id` stays the same across updates. `version` identifies the package release, and `api` is the extension API generation. Panel and collector versions are accounted for through published capabilities.
- `requires` describes platform capabilities. `permissions` limits a specific package's access. A capability being present on the device does not by itself grant the right to use it.
- Public elements are addressed by package and element name, for example `home.rooms/room`. Instances have their own IDs and settings. Reordering cards preserves their bindings.
- Start with self-contained packages. For reuse, export a widget with an input description and copy it into a project through the SDK. Defer dependencies between installed packages and automatic module downloads.
- Reject an unknown required capability, an unsupported version, or an ID conflict before activation. Recheck compatibility at startup after a base update or rollback. Keep incompatible packages disabled with an explanation of the reason.

## Version 1: declarative packages

Design agreed on December 20, 2026. The first version lets a developer add their own screens, a settings section and quick panel tiles. A package contains descriptions, strings and icons only. It has no code, and the panel renders everything in Rust with stock elements. Integrations, Lua, permissions for system actions, signing and the CLI come later under the same `api` field.

### Contribution points

The manifest declares three optional sections. A package may provide any combination of them. They replace the `entry` and `exports` fields of the earlier example, and `requires` and `permissions` are not needed until packages read external sources.

```json
{
  "id": "home.rooms",
  "version": "1.0.0",
  "api": 1,
  "name": { "en": "Rooms", "ru": "Комнаты" },
  "icon": "assets/rooms.svg",
  "screens": ["screens/climate.json"],
  "settings": "settings.json",
  "quick": [
    { "id": "climate", "kind": "open", "screen": "climate", "icon": "assets/rooms.svg" },
    { "id": "compact", "kind": "toggle", "setting": "compact", "icon": "assets/compact.svg" }
  ]
}
```

| Section | What the developer describes | What the panel does |
| --- | --- | --- |
| `screens` | A layout of containers and elements, data bindings and tap actions | Adds the screens to the swipe carousel next to the home screen and renders them with the device typography and colors |
| `settings` | Typed settings with defaults, limits and labels in both languages | Builds the settings page from the shared 660 × 80 rows, stores the values and passes them to the package's screens |
| `quick` | Tiles that open a package screen or switch a package setting | Shows the tiles the user picked in the quick panel |

**Screens.** A screen is a tree of rows, columns and grids. Elements are text, a reading value, an icon or image, a mini chart and a bar. Styles refer to named typography sizes and air quality colors, not to raw pixels and fonts, so package screens match the stock ones. The user enables screens and sets their order in the carousel.

**Settings.** The types are `toggle`, `choice`, `number` with a minimum, maximum and step, `time` and `text`. The panel builds the page itself, so every package gets the same look and touch handling as the stock settings. Values live in `/data/.local-air/extensions/<id>/settings.json`, apart from `display.json`. A package cannot change system settings, and removing it removes its values. The web panel can render the same schema later.

**Quick panel tiles.** A tile is either a shortcut to a package screen (`open`) or a switch bound to a `toggle` setting of the same package (`toggle`). A tile is a round icon button like the stock Wi-Fi, brightness and Settings buttons, and a switch that is on is drawn on a filled circle. The stock buttons come first and the tiles the user picked follow them in one grid of up to three buttons per row: four buttons make two rows of two, five and six make rows of three, and so on. A shorter last row is centered, and so is the whole grid. A tile icon follows the stock ones: an SVG on a 24 by 24 grid with 1.85 wide strokes, round caps and joins, no fill and one color, such as a [Lucide](https://lucide.dev) icon. The panel draws it at 76 px, so the strokes match the stock buttons, and at 48 px inside the circle while the switch is on.

**Shared parts.** Screens, settings pages and quick panel tiles are built from the [LCD UI kit](panel/docs/UI.md), the same tokens, components and layout rules as the stock screens. A package may override color and text tokens for its own screens. Every user-visible string has English and Russian text. Icons are SVG and go through the existing `resvg` renderer. Tap actions come from a fixed list: open a package screen, open the stock history of a reading, switch or set a package setting, and go back.

### Data available to packages

Packages can read all device data: every sensor, including sensors added in later base versions, and the system information shown in diagnostics. They cannot write data or control the device. The contract is versioned with `api`, and the device publishes the names it supports.

| Name | Contents |
| --- | --- |
| `reading.<key>` | Current value of every sensor (CO₂, PM2.5, temperature, humidity, TVOC and any later one) with its state: warming up, no data or stale. Values are in the user's units and include their offsets |
| `history.<key>` | 24-hour and 30-day series for charts |
| `clock` | Local time and date in the user's format |
| `device` | Battery level, external power, Wi-Fi state, uptime, memory, storage, renderer and polling loop status |
| `settings.<name>` | Values of the package's own settings |

### Integration with the panel

Today the [settings menu](panel/src/ui/menu.rs) is a fixed grid of 15 tiles with one free cell, and the [quick panel](panel/src/ui/cards.rs) draws two buttons and the brightness slider at fixed positions.

- The free menu cell becomes an **Add-ons** tile, so the stock grid stays the same. It lists installed packages and lets the user enable or disable each one, order its screens, pick quick panel tiles and open its settings. It shows why a package failed to load and has a **Disable all** control that works without Wi-Fi.
- Navigation gets `Page::Extension(screen)` and `Page::ExtensionSettings(package)`. Both hold indices into the package registry, so `Page` stays `Copy`.
- The registry loads and validates packages at startup and when their files change. A package that fails validation stays disabled with a reason. Stock screens and the collector never depend on packages.
- The first delivery path is a package directory uploaded through the web panel or copied over USB, followed by a reload without restarting the panel. Trial installation with LCD confirmation and rollback follow in stage 2.

### Limits of version 1

Without code, package settings and quick panel tiles affect only the package's own screens. A setting can choose which readings a screen shows, and a tile can open a screen or switch its compact layout. A package cannot change device behaviour, call external services or compute values beyond what the stock elements offer. These need the integrations and the sandboxed logic described below, and each one requires a new `api` capability.

### What works today

The [air-package](crates/air-package/src/lib.rs) crate reads a package directory and checks the manifest, the settings schema and the [screens](crates/air-package/src/screen.rs). The example in [packages/rooms](packages/rooms/manifest.json) declares five settings, one of each type, a [screen](packages/rooms/screens/climate.json), a quick panel button that opens it and one that switches a setting.

The panel keeps a [registry](panel/src/app/packages.rs) of the packages in the directories of one folder. While it holds at least one package, the free menu cell shows an **Add-ons** tile. Without packages the menu and every stock screen stay exactly as before. The Add-ons page lists each package with its version and each package that failed to load, dimmed. A package opens its settings page, built from the schema with the stock list rows: a switch for a toggle and a row with the current value for every other type. Switches work. A choice opens a page of its options with the current one marked. A number opens a page with its value between minus and plus buttons and its range below. Each tap moves it one step and applies at once. A time opens the stock hour and minute wheels of the night schedule, in 12 or 24 hours as the clock is set, and the check mark stores it. Text opens the stock keyboard with the current text and a character count, and OK stores it.

Quick panel buttons that switch a setting join the stock Wi-Fi, brightness and Settings buttons on the [shared grid](crates/air-ui/src/widget/quick.rs), up to six package buttons. A tap flips the setting, and a switch that is on is drawn on a filled circle. Without package buttons the quick panel keeps its stock layout. A button with `"kind": "open"` opens its screen, and back returns to the quick panel. For now every button of every installed package is shown: picking them on the Add-ons page comes later. An icon that does not draw as an SVG fails the package with `bad_icon`. Given a folder for values, the panel writes `<id>/settings.json` there after each change, written like the defaults in the schema, and reads it back when it loads the package. A value that no longer fits the schema, such as a removed option after an update, falls back to its default. The Mac preview keeps values until it quits.

`make preview` on the Mac loads the packages in [packages](packages). To render the pages of one package in English and Russian, run the command below. It checks the package, shows each screen in the home row and halfway there from the quick panel, opens the menu, the Add-ons page, the home screens page, the package's page and each of its screens, flips the first switch, picks the second option of the first choice and moves the first number one step up, opens the first time and the first text, and presses the first quick panel switch, writing a picture of each step. It installs nothing.

```sh
cd panel
cargo run --offline --bin air-display -- --package-preview ../packages/rooms /tmp/rooms
```

A package with problems is refused with every problem at once, each with its file and the JSON pointer of the failing value:

```json
{"ok": false, "errors": [{"code": "bad_value", "file": "settings.json", "path": "/items/1/default", "message": "the id of one of the options is expected"}]}
```

The check refuses an unknown field, a missing English or Russian string, an id that is not lowercase letters, digits and `_`, a duplicate id, a default outside its type, a number default that is not a whole number of steps from the minimum, and a quick button whose screen or toggle setting does not exist. Files must stay inside the package: absolute paths, `..`, links, JSON over 64 KiB and icons over 256 KiB are refused. The panel also refuses a string with a character its fonts cannot draw, such as the subscript in CO₂ or Chinese text without the CJK font.

A screen file has a `title` and a `body`, one node of the tree below. The package page lists its screens above the settings, and a screen opens under the stock header with its title and back button. The screens also join the home row after the quick panel, up to six, under the status bar and without their title. The **Home screens** row at the top of the Add-ons page counts them and opens a switch for every package screen. With six in the row the switches of the others are unavailable. The panel writes the screens the user took out to `<id>/home.json`, such as `{"hidden": ["climate"]}`, next to the setting values. A new screen starts in the row. In the row, a swipe left from the quick panel reaches them, the page dots count them, and with wrap-around the last screen leads back to the first page. Without package screens the home row stays the stock one. While package screens are in the row, the software renderer paints the home pages directly instead of from its cached layer.

```json
{
  "title": { "en": "Climate", "ru": "Климат" },
  "body": { "column": { "gap": 20, "children": [
    { "text": { "value": { "en": "{room}", "ru": "{room}" }, "style": "title" } },
    { "reading": { "setting": "reading", "size": "large" }, "unless": "compact" },
    { "row": { "children": [{ "reading": { "key": "temperature" } }, { "reading": { "key": "humidity" } }] } }
  ] } }
}
```

| Node | Fields | Drawn as |
| --- | --- | --- |
| `column`, `row` | `children`, `gap` 0–60 (20), `justify` start, center, end or space_between, `align` start, center, end or stretch | The air-ui [containers](crates/air-ui/src/container.rs) |
| `grid` | `children`, `columns` 1–4, `gap` | Equal columns, each row as high as its tallest cell |
| `text` | `value` in both languages, `style` title, label, body or note, `muted`, `center` | The stock text styles, wrapped to the width. `{id}` shows the value of a setting |
| `reading` | `key` co2, pm25, tvoc, temperature or humidity, or `setting`, the id of a choice whose option ids are those keys; `size` small or large | The home screen reading with its unit and air quality bar |
| `icon` | `file`, an SVG in the package, `size` 16–240 (48) | White, like the quick panel icons |

Every node may also have `size` in pixels or `fill` with a weight along its container, and `when` or `unless` with the id of a toggle setting. A hidden node takes no space. A screen has at most 48 nodes, 6 levels deep. A mistake is reported with the JSON pointer of the node, and a `{id}` that names no setting with the pointer of the text. Charts, bars and tap actions on screens come later, as does ordering the screens in the row: they follow the order of the packages and of their screens.

On the CGS1 the panel loads the packages in `/data/.local-air/packages`, one folder per package named by its id, and keeps the values of their settings and the hidden home screens in `/data/.local-air/package-values`. The **Add-ons** tab of the web panel lists them and the ones that failed with every problem, installs a package from a chosen folder and removes one after a second click. The browser sends the text of each file, up to 1 MiB in all. The panel writes them to a hidden folder, checks them like the preview does and only then moves the package in place of the installed version, so a package with problems leaves the installed one as it was. Removing a package keeps its values for a later installation. After each change the panel scans its packages again without a restart; a package page that is open returns to the Add-ons page. Packages are not part of backups yet, and a settings reset leaves them installed.

## SDK for users and AI agents

One shared format and one set of checks for every way of working. Documentation, schemas, examples, and tools ship separately from the device image.

| For whom | What the SDK includes | What they can do on their own |
| --- | --- | --- |
| Owner of a ready-made package | Install from file, parameter form from the schema, connection list, review of permissions and changes | Install, bind sensors, configure, and roll back a package from a phone |
| Author | Templates, JSON Schema, element catalog, event and unit descriptions, CLI, simulator, and test data | Check a project without a device, build a portable archive, and share it |
| AI agent | Instructions for working with a project, description of device capabilities, structured errors, snapshots, version comparison, and a read-only mode | Modify an existing project, show the result, and prepare an installation with a known contents and permissions |

### Proposed workflow

Example of future commands. These commands are not yet available on the current firmware.

```sh
cgs ext init rooms --template rooms
cgs ext capabilities --device home --json
cgs ext check ./rooms --json
cgs ext preview ./rooms --fixture stale --output rooms.png
cgs ext test ./rooms --json
cgs ext pack ./rooms --output rooms.cgsx
cgs ext diff rooms.cgsx --device home --json
cgs ext trial rooms.cgsx --device home
cgs ext list --device home --json
cgs ext rollback home.rooms --device home
```

Without a device, use the SDK's local capability profile. When connected, read the actual API versions, the list of elements and sources, available actions, and limits. Before uploading, repeat the check against the target device. `check`, `preview`, `test`, and `diff` install nothing and send no commands to home appliances.

The check result should make it possible to fix the project without reading Rust sources. Example diagnostics for an agent and an editor.

```json
{
  "ok": false,
  "errors": [{
    "code": "input_type_mismatch",
    "file": "ui.json",
    "path": "/screens/0/slots/2/bind/rh",
    "expected": "humidity",
    "actual": "temperature"
  }]
}
```

**SDK validation task.** The owner asks an agent to add a nursery to "Rooms". The agent opens an export of the installed version, checks the device capabilities, modifies the project, and shows before and after snapshots. The comparison shows the new page, the required connection, the size, and the requested permissions. The owner selects the nursery sensor in the web panel. If the owner changed the bedroom in the meantime, the outdated project does not overwrite those changes. After installation, a reverse export is possible for the next edit.

## How the device works

| Component | Responsibility |
| --- | --- |
| `air-service` | Existing sensor polling, history storage, and MQTT publishing. Does not load package code |
| `air-display` | Rendering the validated description, input, system navigation, switching versions between frames. Stock displays are always available |
| Extension manager | Archive validation, version registry, permissions, instance settings, trial, rollback, and diagnostics |
| Integration service | External connections, secrets, data refresh, and snapshot delivery. Runs outside the sensor and rendering loop |
| Sandboxed executor | Event handlers with limits. A failure in one extension must not stop the panel and the collector |

The manager and service in the table are areas of responsibility. Verify the number of processes and memory usage on the CGS1. For local measurements, use [collector snapshots](API.md#air-service-collector) with sample age and status. Open history through the stock display. Do not pass extensions the full `/health` response, profiles, SQLite files, or web panel cookies.

### Integrations and custom logic

1. First support data descriptions in JSON. Each field has a type, unit, measurement time, and availability status. A shared source is polled once for all its cards. Reloading old JSON does not extend the freshness period. If one room is unavailable, the others keep updating.
2. The owner creates a connection on a specific device. It links a name to a permitted address, method, set of fields, or HA entities. The integration service stores the credentials. Secrets are excluded from exports, error messages, and data available to scripts. When importing to another CGS1, bindings are requested again.
3. For non-standard calculations and event reactions, trial Lua as an optional capability. The first example is calculating the temperature difference between two rooms and hiding it when either input goes stale. The package receives only its declared inputs and its own limited state. Rendering stays in Rust.
4. Accept handler source code. Disallow arbitrary OS access, running commands, loading native modules, direct network access, and the file system. Limit time, memory, result size, and event rate. Test hangs, memory exhaustion, and executor termination. Until sandboxing is confirmed on ARM, the device rejects packages that require Lua. An external adapter remains an option for complex integrations.
5. Start with reading from Home Assistant. For control, later provide separate permissions for specific actions and entities, confirmation of the result via HA state, and a ban on replaying commands after the connection is restored. Tests and preview run on mocks.

### Package management

The web panel and CLI use the same operations through the existing authenticated HTTPS server. Keep the description of future operations separate from the [reference of working methods](API.md) until they are implemented.

| Operation | Rules |
| --- | --- |
| Get capabilities, list, status, and export | Versions, active revision, limits, bindings by name, last error. Include an editable project without private data in the export |
| Upload and validate | A separate limited streaming upload for archives. Keep the existing [4096-byte JSON limit](panel/src/web/http.rs). An interrupted upload does not change the active package |
| Compare | Show the difference in files, permissions, connections, and settings. Tie the trial to the hash of the validated package and the current revision. On conflict, request a new comparison |
| Start a trial | Get the owner's approval for new permissions before accessing sources. Enable the temporary version, block real commands, and keep the previous state until confirmation |
| Confirm or cancel | Confirming on the LCD locks in the displayed version. Cancellation, a timeout, or a restart during the trial restores the previous version |
| Disable, enable, roll back, delete | On disable, stop handlers and subscriptions. Roll back a package together with compatible settings without restoring revoked permissions. Deletion does not affect shared connections or history |

### Storage and recovery

- Store packages in a separate data directory, for example `/data/.local-air/extensions/` under the current [layout](device.toml). Do not mix them with executables, `display.json`, or the measurement archive. Store device settings separately from the portable package.
- Validate the archive contents before activation. Limit the number of files, the unpacked size, and the dimensions of decoded images and fonts. Reject paths that escape the package directory, links, duplicate names, and corrupted files. The hash confirms the package contents. For distribution through a catalog, work out author signing separately.
- On the [verified CGS1](HARDWARE.md), the `/data` partition is 112 MiB. Before installing, account for the actual free space, the draft, the active and previous versions, and headroom for history and [database updates](tools/appliance/src/releases.rs). If space is insufficient, refuse before writing. Do not evict history or the stock rollback.
- Prepare the version in a separate directory and validate it in full. After confirmation, sync the files and atomically switch the active version record. On power loss, exactly one complete version must boot. If it crashes again, disable the faulty package. If the registry is corrupted, open the stock readings.
- Keep a way on the LCD to disable all add-ons without Wi-Fi. The panel starts loading with the stock interface and does not wait for the network, user scenarios, or recovery of external sources.

## Stages and acceptance criteria

| Stage | What to do | How to accept |
| --- | --- | --- |
| 1. Mac prototype | [v1 format](#version-1-declarative-packages) with screens, settings and quick panel tiles, loader, validation, "Room" template, snapshots, and package reload between frames | In a single window, replace 1.0.0 with 1.1.0, see the changes in two cards, reject a faulty version, and revert to 1.0.0 |
| 2. CGS1 trial | Install the test base. Add the manager, HTTPS, install from file, CLI, and recovery | Run the full cycle on the LCD without USB after installing the base. Test an interrupted transfer, insufficient space, a concurrent edit, and power loss |
| 3. Integrations | Data types, local sensors, HTTP JSON, and HA reads | Switch the bedroom from JSON to HA without changing the widget. Disconnect HA and check local readings and recovery |
| 4. Programmable packages | Test Lua, limits, and isolation on ARM | A hung script gets disabled, and a healthy package updates. Based on measurements, decide whether Lua ships in the base release or stays experimental |
| 5. SDK v1 release | Freeze the API, schemas, CLI, agent documentation, and examples of a widget, display, integration, theme, and screensaver | A user and an agent independently build and install packages from the published SDK onto a single base build without the firmware source code |

**Verification without rebuilding.** Before and after install, update, disable, rollback, and removal, compare the hashes and PIDs of `air-display` and `air-service`. They must stay the same across the whole cycle unless a reboot is intentional. Check that polling counters increase, calibration offsets persist, and the next quarter-hour is written to history. Separately, after a cold start, verify that the confirmed package persists and an unfinished trial is canceled.

**Resource verification.** Compare the version without add-ons, a single display, and several packages under the same load. Measure the first frame, p50 and p95 frame times during swipes, memory, disk usage, CPU with the display off, and load after repeated updates. Based on the results, set SDK limits and publish them through the capabilities list. Record the results in the [measurement log](panel/docs/COMPARE.md).

After the first user projects, decide which operations are worth moving into the [visual builder](panel/docs/SCREENS.md#visual-editor). The package library, external dependencies, and new runtimes can evolve independently of the first SDK release.
