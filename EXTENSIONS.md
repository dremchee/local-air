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
| 1. Mac prototype | v1 format, loader, validation, "Room" template, snapshots, and package reload between frames | In a single window, replace 1.0.0 with 1.1.0, see the changes in two cards, reject a faulty version, and revert to 1.0.0 |
| 2. CGS1 trial | Install the test base. Add the manager, HTTPS, install from file, CLI, and recovery | Run the full cycle on the LCD without USB after installing the base. Test an interrupted transfer, insufficient space, a concurrent edit, and power loss |
| 3. Integrations | Data types, local sensors, HTTP JSON, and HA reads | Switch the bedroom from JSON to HA without changing the widget. Disconnect HA and check local readings and recovery |
| 4. Programmable packages | Test Lua, limits, and isolation on ARM | A hung script gets disabled, and a healthy package updates. Based on measurements, decide whether Lua ships in the base release or stays experimental |
| 5. SDK v1 release | Freeze the API, schemas, CLI, agent documentation, and examples of a widget, display, integration, theme, and screensaver | A user and an agent independently build and install packages from the published SDK onto a single base build without the firmware source code |

**Verification without rebuilding.** Before and after install, update, disable, rollback, and removal, compare the hashes and PIDs of `air-display` and `air-service`. They must stay the same across the whole cycle unless a reboot is intentional. Check that polling counters increase, calibration offsets persist, and the next quarter-hour is written to history. Separately, after a cold start, verify that the confirmed package persists and an unfinished trial is canceled.

**Resource verification.** Compare the version without add-ons, a single display, and several packages under the same load. Measure the first frame, p50 and p95 frame times during swipes, memory, disk usage, CPU with the display off, and load after repeated updates. Based on the results, set SDK limits and publish them through the capabilities list. Record the results in the [measurement log](panel/docs/COMPARE.md).

After the first user projects, decide which operations are worth moving into the [visual builder](panel/docs/SCREENS.md#visual-editor). The package library, external dependencies, and new runtimes can evolve independently of the first SDK release.
