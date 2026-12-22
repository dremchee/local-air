# Local Air SDK

Local Air is built to be extended by its users. A developer builds an add-on with screens, settings, quick panel tiles, data sources and custom drawing. `lair`, the SDK command-line tool, packs it into a package and installs it on a running CGS1. The SDK covers the whole path from a new project to an installed add-on, for a person or an AI agent. No firmware sources, Rust, ARM compiler, USB or shell access are needed. The monitor keeps measuring the air and recording history while add-ons are installed, updated and removed, and a failing add-on leaves the stock screens available.

[Guide for authors](https://dremchee.github.io/local-air/sdk) · [What works today](#what-works-today) · [Lua and Canvas](docs/LUA-CANVAS.md) · [SDK and CLI](#sdk-for-users-and-ai-agents) · [Roadmap](PLAN.md#5-add-ons-without-rebuilding-the-firmware) · [Device API](API.md)

| A developer wants to | SDK part | Status |
| --- | --- | --- |
| Add screens, a settings page and quick panel tiles | [API 1](#what-works-today): JSON and SVG rendered with the stock UI kit | Works in this tree. Try [Rooms](sdk/examples/rooms) on Mac. The device loader and web installation are in releases from v0.2.11 |
| Add logic, state, touch handlers and their own drawing | [API 2](docs/LUA-CANVAS.md#first-add-on): Lua with native components, inline Canvas and fullscreen screens | Lua screens, settings, taps and inline Canvas [work in the simulator](sdk/README.md#write-the-screen-in-lua). Fullscreen is proposed. Devices get Lua after isolation and recovery tests |
| Create, check, preview, pack and install a project | [`lair` CLI](#sdk-for-users-and-ai-agents), schemas, templates, simulator and structured errors | `lair new`, `check`, `pack`, and `install`, `list` and `remove` over the web panel work in [sdk](sdk). `make sdk` builds a folder with `lair` and the simulator, and `lair dev` runs the whole CGS1 interface on a Mac with the add-on, without the firmware sources. |
| Show data from Home Assistant or an HTTP JSON service | [Named read-only connections](#integrations-and-custom-logic) | Planned |

An add-on is what a developer builds and an owner installs. A package is its manifest and files, packed into one archive for delivery.

The next two sections describe the target platform. For an add-on that works with the current loader, start with the [API 1 manifest](#contribution-points).

## What changes in the base version

A one-time install of a version with the loader, rendering from display descriptions, permission management, and the add-on API will be required. Verify each SDK release against one base build. SDK releases and add-on API generations are versioned independently. Developing the platform itself will require test builds.

| The owner wants to | What is needed after the base version ships |
| --- | --- |
| Change a label, layout, theme, or screensaver, or add a widget | Edit the project and upload its new version |
| Connect a different room to an already installed card | Change the binding on the device. The add-on itself stays the same |
| Add a service with supported HTTP JSON or a new calculation | An add-on with a source description or a handler for a supported runtime |
| Connect a service with a new protocol | An external adapter that serves supported data, or a platform update for built-in protocol support |
| Access a new hardware sensor, add a system permission, or a graphics primitive | A base software update, if it does not yet have the required capability |

Packaging a project on the computer collects the files and checksums. An add-on author does not need the firmware sources, Rust, an ARM compiler, USB, or shell access to the CGS1. Installed local widgets keep working after the computer is turned off, without internet, and without Home Assistant.

## Add-on contents

The unit of installation is a versioned add-on, delivered as a package. A single add-on can contain one card, one integration without a display, or a complete set for a specific task.

| What the add-on provides | What the base version does |
| --- | --- |
| A display with a layout and transitions | Adds it to the carousel, handles gestures and back navigation |
| A widget with typed inputs and settings | Creates multiple instances, binds data to elements, and recalculates touch areas |
| An integration with descriptions of fields, units, and freshness period | Performs permitted requests and passes validated values to subscribers |
| Theme, icons, fonts, screensaver | Validates assets, applies styling, and honors sleep, brightness, and the night schedule |
| Event handler | Receives a data snapshot and an event, returns widget state changes and requests for permitted actions |

The delivery format is a `.lair` archive that [`lair pack`](#working-today) writes. The source project remains a regular directory that can be edited and stored in Git. The archive holds the files the add-on uses, each with a checksum. Test data, notes and snapshots stay on the computer.

```text
rooms/
  manifest.json          ID, versions, capabilities, permissions
  ui.json                displays, widgets, and source bindings
  assets/                assets in use
  fixtures/              test responses for preview
  tests/                 touch and failure scenarios
```

This is the proposed layout for the [two-room design study](panel/docs/SCREENS.md#display-description). Its `ui.json` and reusable widget fields are exploratory. For executable add-ons, see the [proposed Lua manifest](docs/LUA-CANVAS.md#first-add-on).

- `id` stays the same across updates. `version` identifies the add-on release, and `api` is the add-on API generation. Panel and collector versions are accounted for through published capabilities.
- `requires` describes platform capabilities. `permissions` limits a specific add-on's access. A capability being present on the device does not by itself grant the right to use it.
- Public elements are addressed by add-on and element name, for example `home.rooms/room`. Instances have their own IDs and settings. Reordering cards preserves their bindings.
- Start with self-contained add-ons. For reuse, export a widget with an input description and copy it into a project through the SDK. Defer dependencies between installed add-ons and automatic module downloads.
- Reject an unknown required capability, an unsupported version, or an ID conflict before activation. Recheck compatibility at startup after a base update or rollback. Keep incompatible add-ons disabled with an explanation of the reason.

## Version 1: declarative add-ons

API 1 lets authors add screens, a settings section and quick panel tiles using JSON, bilingual labels and SVG icons. The panel renders them in Rust. Add-ons contain no executable code.

### Contribution points

The manifest declares three optional sections. An add-on may provide any combination of them.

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
| `screens` | A layout of containers and elements with local data bindings | Adds the screens to the swipe carousel next to the home screen and renders them with the device typography and colors |
| `settings` | Typed settings with defaults, limits and labels in both languages | Builds the settings page from the shared 660 × 80 rows, stores the values and passes them to the add-on's screens |
| `quick` | Tiles that open an add-on screen or switch an add-on setting | Adds tiles in add-on order up to the shared limit |

**Screens.** Combine rows, columns and grids with text, readings and SVG icons. The owner picks which screens appear in the carousel. The [node reference](#what-works-today) lists the available fields and limits.

**Settings.** The types are `toggle`, `choice`, `number` with a minimum, maximum and step, `time` and `text`. The panel builds the page and keeps values in `/data/.local-air/package-values/<id>/settings.json`. Removing an add-on preserves its values for reinstallation.

**Quick panel tiles.** A tile is either a shortcut to an add-on screen (`open`) or a switch bound to a `toggle` setting of the same add-on (`toggle`). A tile is a round icon button like the stock Wi-Fi, brightness and Settings buttons, and a switch that is on is drawn on a filled circle. The stock buttons come first and the add-on tiles follow them in one grid of up to three buttons per row: four buttons make two rows of two, five and six make rows of three, and so on. A shorter last row is centered, and so is the whole grid. A tile icon follows the stock ones: an SVG on a 24 by 24 grid with 1.85 wide strokes, round caps and joins, no fill and one color, such as a [Lucide](https://lucide.dev) icon. The panel draws it at 76 px, so the strokes match the stock buttons, and at 48 px inside the circle while the switch is on.

**Shared parts.** Screens, settings and tiles use the [LCD UI kit](panel/docs/UI.md). Labels have English and Russian text. Icons use the existing SVG renderer.

### Data available to add-ons

API 1 exposes local readings through the stock `reading` element. The supported keys are `co2`, `pm25`, `tvoc`, `temperature` and `humidity`, the keys of the [sensor registry](docs/SENSORS.md). An add-on can insert its own settings in labels, select a reading or hide a node. History, device diagnostics, external connections and arbitrary tap handlers are outside API 1. The proposed [Lua snapshot](docs/LUA-CANVAS.md#what-a-callback-receives) specifies access to individual values.

### Integration with the panel

The [registry](panel/src/app/packages.rs) loads up to 16 add-ons. The menu exposes **Add-ons** when it has installed or failed entries. The web panel handles folder uploads and removals. Ordering screens, choosing individual quick tiles, disabling all add-ons offline, trial installation and rollback remain planned.

### Limits of version 1

Without code, add-on settings and quick panel tiles affect only the add-on's own screens. A setting can choose which readings a screen shows, and a tile can open a screen or switch its compact layout. An add-on cannot change device behaviour, call external services or compute values beyond what the stock elements offer. These need the integrations and the sandboxed logic described below, and each one requires a new `api` capability.

### What works today

The [air-package](extensions/air-package/src/lib.rs) crate reads a package directory and checks the manifest, the settings schema and the [screens](extensions/air-package/src/screen.rs). The example in [packages/rooms](sdk/examples/rooms/manifest.json) declares five settings, one of each type, a [screen](sdk/examples/rooms/screens/climate.json), a quick panel button that opens it and one that switches a setting.

The panel keeps a [registry](panel/src/app/packages.rs) of the add-ons in the directories of one folder. While it holds at least one add-on, the free menu cell shows an **Add-ons** tile. Without add-ons the menu and every stock screen stay exactly as before. The Add-ons page lists each add-on with its version and each add-on that failed to load, dimmed. An add-on opens its settings page, built from the schema with the stock list rows: a switch for a toggle and a row with the current value for every other type. Switches work. A choice opens a page of its options with the current one marked. A number opens a page with its value between minus and plus buttons and its range below. Each tap moves it one step and applies at once. A time opens the stock hour and minute wheels of the night schedule, in 12 or 24 hours as the clock is set, and the check mark stores it. Text opens the stock keyboard with the current text and a character count, and OK stores it.

Quick panel buttons that switch a setting join the stock Wi-Fi, brightness and Settings buttons on the [shared grid](interface/air-ui/src/widget/quick.rs), up to six add-on buttons. A tap flips the setting, and a switch that is on is drawn on a filled circle. Without add-on buttons the quick panel keeps its stock layout. A button with `"kind": "open"` opens its screen, and back returns to the quick panel. The first six buttons appear automatically. Choosing individual tiles comes later. An icon that does not draw as an SVG fails the add-on with `bad_icon`. Given a folder for values, the panel writes `<id>/settings.json` there after each change, written like the defaults in the schema, and reads it back when it loads the add-on. A value that no longer fits the schema, such as a removed option after an update, falls back to its default. The Mac preview keeps values until it quits.

`make preview` on the Mac loads the [Rooms example](sdk/examples/rooms) and the add-ons in the local sandbox [packages](packages/README.md), which Git ignores. To render the pages of one add-on in English and Russian, run the command below. It checks the add-on, shows each screen in the home row and halfway there from the quick panel, opens the menu, the Add-ons page, the home screens page, the add-on's page and each of its screens, flips the first switch, picks the second option of the first choice and moves the first number one step up, opens the first time and the first text, and presses the first quick panel switch, writing a picture of each step. It installs nothing.

```sh
cd panel
cargo run --offline --bin air-display -- --package-preview ../sdk/examples/rooms /tmp/rooms
```

An add-on with problems is refused with every problem at once, each with its file and the JSON pointer of the failing value:

```json
{"ok": false, "errors": [{"code": "bad_value", "file": "settings.json", "path": "/items/1/default", "message": "the id of one of the options is expected"}]}
```

The check refuses an unknown field, a missing English or Russian string, an id that is not lowercase letters, digits and `_`, a duplicate id, a default outside its type, a number default that is not a whole number of steps from the minimum, and a quick button whose screen or toggle setting does not exist. Files must stay inside the package: absolute paths, `..`, links, JSON over 64 KiB and icons over 256 KiB are refused. The panel also refuses a string with a character its fonts cannot draw, such as the subscript in CO₂ or Chinese text without the CJK font.

A screen file has a `title` and a `body`, one node of the tree below. The add-on page lists its screens above the settings, and a screen opens under the stock header with its title and back button. The screens also join the home row after the quick panel, up to six, under the status bar and without their title. The **Home screens** row at the top of the Add-ons page counts them and opens a switch for every add-on screen. With six in the row the switches of the others are unavailable. The panel writes the screens the user took out to `<id>/home.json`, such as `{"hidden": ["climate"]}`, next to the setting values. A new screen starts in the row. In the row, a swipe left from the quick panel reaches them, the page dots count them, and with wrap-around the last screen leads back to the first page. Without add-on screens the home row stays the stock one. While add-on screens are in the row, the software renderer paints the home pages directly instead of from its cached layer.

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
| `column`, `row` | `children`, `gap` 0–60 (20), `justify` start, center, end or space_between, `align` start, center, end or stretch | The air-ui [containers](interface/air-ui/src/container.rs) |
| `grid` | `children`, `columns` 1–4, `gap` | Equal columns, each row as high as its tallest cell |
| `text` | `value` in both languages, `style` title, label, body or note, `muted`, `center` | The stock text styles, wrapped to the width. `{id}` shows the value of a setting |
| `reading` | `key` co2, pm25, tvoc, temperature or humidity, or `setting`, the id of a choice whose option ids are those keys; `size` small or large | The home screen reading with its unit and air quality bar |
| `icon` | `file`, an SVG in the package, `size` 16–240 (48) | White, like the quick panel icons |

Every node may also have `size` in pixels or `fill` with a weight along its container, and `when` or `unless` with the id of a toggle setting. A hidden node takes no space. A screen has at most 48 nodes, 6 levels deep. A mistake is reported with the JSON pointer of the node, and a `{id}` that names no setting with the pointer of the text. Charts, bars and tap actions on screens come later, as does ordering the screens in the row: they follow the order of the add-ons and of their screens.

On the CGS1 the panel loads the add-ons in `/data/.local-air/packages`, one folder per add-on named by its id, and keeps the values of their settings and the hidden home screens in `/data/.local-air/package-values`. The **Add-ons** tab of the web panel lists them and the ones that failed with every problem, installs an add-on from a `.lair` file or a chosen folder and removes one after a second click. The browser [unpacks the archive](panel/web/archive.ts) and sends the text of each file, up to 1 MiB in all. The [installer](panel/src/web/addons.rs) stages the files and checks the schema. The [panel](panel/src/ui/package.rs) then checks the staged add-on against its fonts and draws every icon, with the same checks it applies when it loads add-ons. Only an add-on that passes both replaces the installed version. A rejected update, or a panel that does not answer, leaves the old version in place. Removing an add-on keeps its values for a later installation. After each change the panel scans its add-ons again without a restart. An open add-on page returns to the Add-ons page. Add-ons are not part of backups yet, and a settings reset leaves them installed.

## Version 2 proposal for Lua and Canvas

[Lua and Canvas](docs/LUA-CANVAS.md) defines the proposed author API and [implementation plan](docs/LUA-CANVAS.md#implementation-plan). Keep API 1 for declarative add-ons. Add API 2 for authors who want computations, event handlers, state or custom drawing. A Lua view can use stock components, insert a canvas in the layout or fill the 720 × 720 screen. The panel validates and paints the output and retains control of system gestures.

The two-file CO2 gauge of the `lua` template runs in the simulator with a native threshold setting and a tap target. It uses only local readings. Fullscreen animation, an Eyes prototype and tests on ARM follow. This work can proceed independently of the external integration service.

## SDK for users and AI agents

One shared format and one set of checks for every way of working. Documentation, schemas, examples, and tools ship separately from the device image.

| For whom | What the SDK includes | What they can do on their own |
| --- | --- | --- |
| Owner of a ready-made add-on | Install from file, parameter form from the schema, connection list, review of permissions and changes | Install, bind sensors, configure, and roll back an add-on from a phone |
| Author | Templates, JSON Schema, element catalog, event and unit descriptions, CLI, simulator, and test data | Check a project without a device, build a portable archive, and share it |
| AI agent | Instructions for working with a project, description of device capabilities, structured errors, snapshots, version comparison, and a read-only mode | Modify an existing project, show the result, and prepare an installation with a known contents and permissions |

### Working today

`lair` lives in [sdk](sdk) and needs neither the firmware sources nor a CGS1. Build it once with `make lair`, or build the whole SDK with `make sdk`.

```sh
target/release/lair new my-air --name "My air"
target/release/lair check my-air
target/release/lair check my-air --json
target/release/lair pack my-air
target/release/lair login 192.168.1.20
target/release/lair install my-air
target/release/lair list
target/release/lair remove home.my_air
target/release/lair host
target/release/lair logout
```

`new` writes a project into a folder with no visible files from the `basic` template, from `--template lua`, a [gauge drawn in code](sdk/README.md#write-the-screen-in-lua), or from `--template rooms`, a copy of the [Rooms example](sdk/examples/rooms). A Lua add-on runs in the simulator only, and `install` refuses it. The id defaults to `home.` and the folder name, and `--id` sets another one. Every new project passes its own check. `check` runs the same schema check as the panel before installation and prints every problem with its file and JSON pointer. `--json` prints the answer of the web panel's install route. The exit code is 0 for a valid add-on, 1 for problems and 2 for bad arguments. Whether the panel's fonts draw every text and every icon renders is checked on the CGS1 during installation. Install the folder or its archive with `lair install` or from the **Add-ons** tab of the web panel.

`pack` runs `check`, writes the files the add-on uses into `ID-VERSION.lair` in the current folder, or into the file of `--output`, and checks the archive once more on its own. It lists the visible files it left out. For a Lua add-on it takes every SVG, since the code may draw any of them. The archive is a ZIP file with a CRC-32 per file, and the same project always gives the same bytes. It has no signature. `check`, `dev` and `install` accept an archive in place of a folder. They refuse unusual paths, links, damaged files and more than 64 files or 1 MiB. [Firmware packages](docs/OTA.md) use the same extension with a different header and are refused with a hint.

`make sdk` builds `target/sdk` on a Mac: `bin/lair`, the simulator, the examples and a [guide](sdk/README.md). Copy the folder anywhere. `make sdk-archive` packs it into one file, and [GitHub Actions](docs/RELEASE.md#sdk) publishes the same archive as an SDK release of its own. `bin/lair dev my-air` opens the project in the simulator without the firmware sources. `LAIR_SIMULATOR` picks another simulator program. The SDK has no Apple developer signature.

The simulator is the emulator that `make emulator` builds and opens from a checkout. `make emulator ADDON=my-air` runs the whole CGS1 interface in a 720 × 720 window on a Mac, built from a clean clone, with the add-on in `my-air` as its only installed add-on. Its screens appear in the home row and its settings under **Settings → Add-ons**, as on a device. The window checks the folder twice a second and loads the add-on again after a save. Problems, including text the panel's fonts cannot draw, are printed in the terminal, the title shows the add-on and its state, and the Add-ons page lists them. Keys 1 to 5 pick a reading, ↑ and ↓ change it, 0 takes its data away and gives it back, and Esc returns home. Setting values are kept between runs. The [side panel](sdk/README.md) sets sensor faults, Wi-Fi, MQTT, web access, updates, power, clock and language, so an add-on can be seen next to every state of the device, and lists each load of the add-on with its problems under Logs. When `lair dev` opened the window, a button there installs the add-on on the CGS1 from `lair login` after a second click that confirms the address. The rest is [made up in the simulator](panel/tools/desktop/src/controls.rs). The first run builds the window and a simulated day of readings, which takes a few minutes.

`login` signs in to the web panel at a local IPv4 address with the user `root` and the password of the web panel, typed without echo or taken from `LAIR_PASSWORD`. The first login, while the panel still has its first password, waits for a tap on the CGS1 screen, as in a browser. The session cookie is saved in `~/.config/lair/session.json`, readable only by its owner, or in `$LAIR_HOME`. It lasts as long as a browser session and goes only to the CGS1 it came from. `install` runs `check` first, so an add-on with problems never leaves the computer, then sends every visible file of the folder to the route the **Add-ons** page uses. The panel checks the files again with its fonts and icons and keeps the installed version when anything fails. `lair` prints those problems. `list` shows the folder name, id, version and name of each installed add-on and the problems of the ones that failed to load. `remove` takes the folder name from `list`, and the add-on's setting values stay for a later installation. `--host ADDRESS` or `LAIR_HOST` picks a CGS1 other than the saved one, and `--json` prints the panel's answer. Problems with the work exit with 1, without the usage text.

`cargo test --offline --locked` in `sdk` writes every template into a temporary folder and checks it, compares the Rooms template with the example file by file, refuses to write into a folder that is not empty, checks the JSON answer, exit codes and argument errors, checks that `install` sends no hidden file, packs every template and refuses damaged or hostile archives, and runs login, list, install, remove and logout against a stand-in panel that refuses a wrong Host, Origin, content type or session, as the panel does. The emulator was tried on the basic template: a broken `settings.json` was reported in the terminal and the fixed file loaded again. Its tests in [panel/tools/desktop](panel/tools/desktop/src/addon.rs) reload Rooms after an edit and change, remove and restore a reading. Run with `make preview-check`, the [state tests](panel/tools/desktop/src/controls/tests.rs) check that each option of the side panel changes its screen and that scans, web requests and shutdown finish. `login`, `install`, `list` and `remove` were tried against `make web-preview`: two add-ons installed, listed, removed, and an unknown name refused.

### Proposed workflow

The commands below are planned.

```sh
lair new rooms --template rooms
lair capabilities --device home --json
lair check ./rooms --json
lair preview ./rooms --fixture stale --output rooms.png
lair test ./rooms --json
lair diff rooms.lair --device home --json
lair trial rooms.lair --device home
lair list --device home --json
lair rollback home.rooms --device home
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

The following table assigns responsibilities for the proposed platform. Only the [current implementation](#what-works-today) is available today.

| Component | Responsibility |
| --- | --- |
| `air-service` | Existing sensor polling, history storage, and MQTT publishing. Does not load add-on code |
| `air-display` | Rendering the validated description, input, system navigation, switching versions between frames. Stock displays are always available |
| Add-on manager | Archive validation, version registry, permissions, instance settings, trial, rollback, and diagnostics |
| Integration service | External connections, secrets, data refresh, and snapshot delivery. Runs outside the sensor and rendering loop |
| Sandboxed executor | Event handlers with limits. A failure in one add-on must not stop the panel and the collector |

The manager and service in the table are areas of responsibility. Verify the number of processes and memory usage on the CGS1. For local measurements, use [collector snapshots](API.md#air-service-collector) with sample age and status. Open history through the stock display. Do not pass add-ons the full `/health` response, profiles, SQLite files, or web panel cookies.

### Integrations and custom logic

1. First support data descriptions in JSON. Each field has a type, unit, measurement time, and availability status. A shared source is polled once for all its cards. Reloading old JSON does not extend the freshness period. If one room is unavailable, the others keep updating.
2. The owner creates a connection on a specific device. It links a name to a permitted address, method, set of fields, or HA entities. The integration service stores the credentials. Secrets are excluded from exports, error messages, and data available to scripts. When importing to another CGS1, bindings are requested again.
3. Use the [Lua and Canvas contract](docs/LUA-CANVAS.md#logic-and-state) for custom logic and drawing. Once named sources work, compute the temperature difference between two rooms and hide it when either input goes stale.
4. Accept handler source code. Disallow arbitrary OS access, running commands, loading native modules, direct network access, and the file system. Limit time, memory, result size, and event rate. Test hangs, memory exhaustion, and executor termination. Until sandboxing is confirmed on ARM, the device rejects add-ons that require Lua. An external adapter remains an option for complex integrations.
5. Start with reading from Home Assistant. For control, later provide separate permissions for specific actions and entities, confirmation of the result via HA state, and a ban on replaying commands after the connection is restored. Tests and preview run on mocks.

### Add-on management

The proposed CLI should share the authenticated web panel operations. Keep the description of future operations separate from the [reference of working methods](API.md) until they are implemented.

| Operation | Rules |
| --- | --- |
| Get capabilities, list, status, and export | Versions, active revision, limits, bindings by name, last error. Include an editable project without private data in the export |
| Upload and validate | A separate limited streaming upload for archives. Keep the existing [4096-byte JSON limit](panel/src/web/http.rs). An interrupted upload does not change the active add-on |
| Compare | Show the difference in files, permissions, connections, and settings. Tie the trial to the hash of the validated package and the current revision. On conflict, request a new comparison |
| Start a trial | Get the owner's approval for new permissions before accessing sources. Enable the temporary version, block real commands, and keep the previous state until confirmation |
| Confirm or cancel | Confirming on the LCD locks in the displayed version. Cancellation, a timeout, or a restart during the trial restores the previous version |
| Disable, enable, roll back, delete | On disable, stop handlers and subscriptions. Roll back an add-on together with compatible settings without restoring revoked permissions. Deletion does not affect shared connections or history |

### Storage and recovery

- Keep add-ons in `/data/.local-air/packages/` under the current [layout](device.toml). Do not mix them with executables, `display.json`, or the measurement archive. Store device settings separately from the portable package.
- Validate the archive contents before activation. Limit the number of files, the unpacked size, and the dimensions of decoded images and fonts. Reject paths that escape the package directory, links, duplicate names, and corrupted files. The hash confirms the package contents. For distribution through a catalog, work out author signing separately.
- On the [verified CGS1](HARDWARE.md), the `/data` partition is 112 MiB. Before installing, account for the actual free space, the draft, the active and previous versions, and headroom for history and [database updates](tools/appliance/src/releases.rs). If space is insufficient, refuse before writing. Do not evict history or the stock rollback.
- Prepare the version in a separate directory and validate it in full. After confirmation, sync the files and atomically switch the active version record. On power loss, exactly one complete version must boot. If it crashes again, disable the faulty add-on. If the registry is corrupted, open the stock readings.
- The panel starts with the stock interface and does not wait for the network, user scenarios, or recovery of external sources. An API 1 add-on has no code and shows its screens only after the quick panel, so it cannot block the stock screens. Disabling add-ons from the LCD without Wi-Fi comes with [programmable add-ons](docs/LUA-CANVAS.md#implementation-plan).

## Stages and acceptance criteria

| Stage | What to do | How to accept |
| --- | --- | --- |
| 1. CGS1 trial | Install the test base. Add the manager, HTTPS, install from file, CLI, and recovery | Run the full cycle on the LCD without USB after installing the base. Test an interrupted transfer, insufficient space, a concurrent edit, and power loss |
| 2. Integrations | Data types, local sensors, HTTP JSON, and HA reads | Switch the bedroom from JSON to HA without changing the widget. Disconnect HA and check local readings and recovery |
| 3. Programmable add-ons | Build the [Lua prototype on Mac](docs/LUA-CANVAS.md#implementation-plan) alongside stage 1. Verify recovery, limits and isolation on ARM before enabling Lua on devices | A hung script gets disabled, and a healthy add-on updates. Based on measurements, decide whether Lua ships in the base release or stays experimental |
| 4. SDK v1 release | Freeze the API, schemas, CLI, agent documentation, and examples of a widget, display, integration, theme, and screensaver | A user and an agent independently build and install add-ons from the published SDK onto a single base build without the firmware source code |

**Verification without rebuilding.** Before and after install, update, disable, rollback, and removal, compare the hashes and PIDs of `air-display` and `air-service`. They must stay the same across the whole cycle unless a reboot is intentional. Check that polling counters increase, calibration offsets persist, and the next quarter-hour is written to history. Separately, after a cold start, verify that the confirmed add-on persists and an unfinished trial is canceled.

**Resource verification.** Compare the version without add-ons, a single display, and several add-ons under the same load. Measure the first frame, p50 and p95 frame times during swipes, memory, disk usage, CPU with the display off, and load after repeated updates. Based on the results, set SDK limits and publish them through the capabilities list. Record the results in the [measurement log](panel/docs/COMPARE.md).

After the first user projects, decide which operations are worth moving into the [visual builder](panel/docs/SCREENS.md#visual-editor). The add-on library, external dependencies, and new runtimes can evolve independently of the first SDK release.
