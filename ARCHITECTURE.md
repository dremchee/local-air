# Local Air architecture

Use the five logical groups to locate a change, then check [resource ownership](#resource-ownership) before moving code. **Current** describes the implementation in this repository. **Target** describes the intended design. **Invariants** are the guarantees each migration step must preserve. The [migration plan](docs/ARCHITECTURE-MIGRATION.md) identifies the implementation steps and their acceptance criteria. The [product roadmap](PLAN.md) tracks releases and device acceptance.

## Goals

Local Air is an offline-first embedded platform for the Qingping CGS1. It runs on its existing Linux system, using the stock hardware interfaces and preserving the supported installation and recovery paths.

- Keep polling and recording through network outages and recoverable display failures. Preserve the archive when the supervisor must end a session.
- Support the existing CGS1 hardware variants and allow another device to be added when there is a concrete implementation to support.
- Keep the LCD and web interface responsive, with bounded memory, CPU time, storage writes, and background operations.
- Let people add their own screens in Rust and see them in a simulator before they reach a device.
- Keep the architecture understandable for a single maintainer and agents working on focused changes.

## Design principles

The architecture draws on two operating systems written in Rust.

- [Tock](https://book.tockos.org/doc/design) uses hardware interface traits, portable drivers, board-specific configuration, independent I/O operations, and explicit capabilities. Local Air applies these ideas at the Linux application level. Introduce a hardware abstraction when a real driver or simulator needs the same contract.
- [Redox](https://github.com/redox-os/book/blob/master/src/user-space.md) places system services behind [Scheme interfaces](https://github.com/redox-os/book/blob/master/src/scheme-operation.md). Local Air adopts explicit service ownership and narrow request interfaces. Keep related services together in a process while their resource requirements and failure behavior permit it.

Prefer concrete Rust types, enums, functions, and modules. Add a crate when it provides a meaningful dependency boundary or reusable implementation. Board differences should normally be resolved by a runtime hardware profile. Use Cargo features for genuinely different build requirements, such as the device asset mode or renderer target.

## Logical structure

The five groups provide the shared vocabulary for product development and reviews. The names describe the intended ownership of code and data. Physical directories can follow these groups as the migration progresses.

```text
Local Air
├── platform/       # Board profiles, hardware adapters and driver integration
├── core/           # Sensor processing, domain state and history
├── services/       # Supervision, Wi-Fi, MQTT, power, updates and maintenance
├── interface/      # LCD, web interface and client-side application state
└── simulator/      # Virtual sensors, clocks, scenarios and desktop preview
```

The Cargo workspace in [Cargo.toml](Cargo.toml) is the common build graph. Host maintenance tools, `xtask`, release scripts, the installation site, and documentation support these five groups.

### Responsibilities and current code

| Group | Target responsibility | Current starting points |
| --- | --- | --- |
| Platform | Detect hardware, own access to the underlying driver or device, translate hardware observations into typed results, expose supported features | [device-paths](platform/device-paths/), [sensor protocols](station/src/sensors/), [hardware detection](station/src/live/hardware.rs), [physical CO₂](station/src/live/co2.rs), [RTC access](station/src/live/clock/rtc.rs), [panel device integration](panel/src/device/) |
| Core | Sensor definitions, measurement processing, lifecycle and freshness, compensation, calibration state, history and the canonical reading model | [air-sensors](core/sensors/), [air-offsets](core/offsets/), [model](station/src/model.rs), [lifecycle](station/src/lifecycle.rs), [feed](station/src/live/feed.rs), [clock trust](station/src/live/clock.rs), [history](station/src/history/) |
| Services | Manage system resources and long-running operations, report status, enforce prerequisites, coordinate recovery | [supervisor](station/src/supervisor/), [MQTT](station/src/mqtt/), [physical API](station/src/server/physical/), [panel services](panel/src/services/), [Wi-Fi driver](services/wifi/), [launcher scripts](station/scripts/appliance/) |
| Interface | Present information and collect user intent, manage navigation and presentation preferences, authenticate web requests and forward approved actions | [application state](panel/src/app/), [LCD UI](panel/src/ui/), [web API](panel/src/web/), [web frontend](panel/web/) and [air-ui](interface/ui/) |
| Simulator | Supply deterministic hardware events, accelerated time, replay, and real application previews against the shared contracts | [simulation](station/src/simulation/), [desktop preview](panel/tools/desktop/), [Docker stand](panel/scripts/stand.sh), [simulation guide](station/docs/SIMULATION.md) |

Some existing directories contain responsibilities from multiple groups. Resolve their dependencies and ownership before moving the files. A logical group may consist of several existing modules or crates.

## Runtime model

**Current.** Two firmware binaries serve three process roles in steady state. The supervisor starts the display after the collector reports its first completed cycle.

```text
Linux launcher
└── air-service --appliance                 supervisor
    ├── air-service --station --port 18787  collector and read-only HTTP API
    └── air-display --station-panel         LCD and web
```

Each program links the Platform adapters it needs. The [firmware builds](docs/DEVELOPMENT.md) use ARMv7 musl for `air-service` and ARMv7 glibc for `air-display` to match the device's Mali ABI.

**Startup recovery.** Before starting Wi-Fi maintenance or the collector, the [supervisor](station/src/supervisor/appliance/reset.rs) checks for an interrupted [settings reset](panel/README.md#interrupted-settings-reset) (`.reset-v1`) or [backup restore](docs/OTA.md#backup) (`.restore-v1`). If either operation is pending, the supervisor runs the pinned base panel with `--recover-settings`. Startup resumes only after a successful exit with both markers absent. Invalid or conflicting markers, failure or timeout block startup. Recovery must work without the collector API.

**Display failures.** A failed trial display falls back to the base panel without consuming its restart allowance. The [supervisor](station/docs/APPLIANCE.md#how-the-protection-works) restarts the base panel after one failure while the collector keeps recording. A second base failure within 120 seconds or loss of the collector ends the session. A responsive collector saves a checkpoint before exit. The launcher handles fallback.

### Target dependencies and communication

- Core owns the domain model and processing rules. It receives observations with explicit status and timing, and persists history through its storage implementation. Keep the mathematical and state-transition logic independent of Linux, egui, web and extension runtime dependencies.
- System services coordinate Core, Platform and their own resource access. Existing protected functions and state machines provide the initial service implementations.
- Interface depends on typed service requests, results and snapshots. Interface-specific state such as scrolling and layout belongs to Interface. Permission enforcement belongs to the host service.
- Simulator supplies controlled observations and time. Reuse the same domain rules for shared scenarios and document which device operations each simulator supports.

Begin with typed Rust calls at boundaries inside the same process. For operations that cross the existing supervisor, collector and display process boundaries, use the existing protocols where they fit. In particular, keep the collector's public read API separate from privileged command handling. A private Unix socket in the session directory is a candidate for local control if a service needs a request/reply transport. Add it when the first concrete client requires it. Bound requests, replies and outstanding operations, handle disconnects, and validate client and session identity and compatibility before granting access to mutations.

### Resource ownership

An owner defines how a resource is read, changed and recovered. Keep existing locks, markers and handoffs until the replacement passes the same recovery and compatibility checks.

| Resource | Current | Target | Invariants |
| --- | --- | --- | --- |
| Sensor I/O and readings | Independent collector runners publish through `Feed` | Collector owns Core processing and uses Platform adapters | Slow channels cannot block other sensors. Display and MQTT consume snapshots. The launcher finishes an interrupted PM2.5 power-off (`pm25.dirty`) before the stock firmware starts. |
| Sensor settings and calibration | Panel writes requests to `display.json`. Collector applies them and reports progress via `/v1/state`. | Panel requests changes through typed operations. Collector controls hardware. | Preserve [run counters](#sensor-requests) across reset, restore and panel trials. |
| Preferences | Panel is the only writer of `display.json` and `time.json`. Collector reads offsets, the clock mode, the PM2.5 schedule and NTP servers from them. | Panel owns presentation settings. Sensor and clock settings become typed requests. | Replace files atomically. A damaged profile stays read-only. |
| History and backup | Collector records samples. Panel starts a one-shot `air-service --archive-v1` helper for [export and restore](docs/OTA.md#backup). Only the service links SQLite on the device. | Collector owns recording and corrections. Coordinate imports with the archive owner. | Preserve existing samples, corrections, checkpoints and restartable import. |
| [Wi-Fi](station/docs/NETWORK.md) | Supervisor connects, forgets, reconnects and recovers an interrupted operation at the request of the panel, manages supplicant and DHCP, and reports the link in `wifi.status`. Panel scans, clears the profiles in a settings reset, and makes the other changes itself only under an older supervisor. Both use `wifi.lock` and recovery markers. | Supervisor's network service owns Wi-Fi mutations, leases and reconnects. The panel's settings reset stays one transaction under `wifi.lock`. | Protect credentials, recover connections and keep polling independent of network delays. |
| Clock | Launcher loads the RTC at boot. Collector checks clock trust, runs network sync, and sets the system clock and RTC. Panel submits a manual date only in reply to the collector's `clock.offer`. Network service reports lease validity. | Keep hardware access, synchronization and timestamp validation separate. | Use monotonic time for freshness and trusted UTC for history. |
| MQTT | Panel saves the profile. Collector applies its revision and reports status. | Collector's MQTT service owns publishing and connection state. | Keep credentials private and distinguish saved settings from the applied revision. |
| Supervision | Supervisor monitors collector and display progress. | Supervisor owns child lifetimes. Launcher owns the stock firmware handoff. | Preserve independent display restart, trial fallback and bounded retries. |
| [Shutdown](station/docs/APPLIANCE.md#low-battery-shutdown) | Four sources publish the same one-use `shutdown.request`: the panel after LCD confirmation, the supervisor on low battery in permanent mode, the OTA watcher to install an update, and the launcher guard to finish a USB installation. | Supervisor coordinates shutdown. Launcher controls power. | Every path requires a valid session ticket, a collector checkpoint and final launcher checks. A database that refuses the checkpoint does not block the shutdown. A request never replaces an earlier one. |
| [Firmware updates](docs/OTA.md#switchover-and-recovery) | For Wi-Fi updates, the panel verifies the signature and requires LCD confirmation. The [browser USB updater](docs/OTA.md#usb-updates-on-an-installed-monitor) stages a signed pair itself and confirms in the browser. The external OTA manager and watcher activate, monitor and roll back the pair. | Keep update verification in the panel service and recovery outside the replaceable pair. | Recheck the signed package on confirmation. Preserve trial health checks and rollback to the verified pair. |
| LCD and navigation | Panel renders with GPU or software and controls brightness. | Interface owns presentation and uses Platform for device access. | Keep software fallback and a single display hardware owner. |
| [Web access](API.md) | Panel authenticates web clients and routes approved requests. | Interface handles sessions. Services enforce operation prerequisites. | Preserve required physical confirmation and keep the collector API read-only. |
| Diagnostic journal | Off by default. The panel turns it on and clears it. Each process appends to its own bounded file. | Keep the shared [air-journal](crates/journal/) implementation. | No network names, credentials or keys. Bounded flash writes. |

### Sensor requests

The panel uses `display.json` for both preferences and durable sensor requests. Each counter has distinct restart semantics.

- When re-enabling [PM2.5](station/docs/APPLIANCE.md#pm25-restart), the panel increments `pm25_run`. The collector discards frames from the previous run even if the switch changed twice between polls.
- The panel requests [CO₂ calibration](station/docs/APPLIANCE.md#co2-calibration-and-abc) with `co2_calibration_run` and `co2_calibrate`. The collector must never replay a calibration request found at startup.
- For a [TVOC reset](station/docs/APPLIANCE.md#tvoc-reset), the collector compares `tvoc_reset_run` with the last accepted run in the archive. It removes the saved baseline before recording the run, so an interrupted reset ends in a full initialization. A restart must neither lose a pending reset nor repeat an accepted one.

The panel is the only writer of these fields and the collector is the only one that acts on them. A request is committed when `display.json` is replaced. The collector reads the file on its next cycle, so no request needs a reply channel.

| | PM2.5 | CO₂ calibration | TVOC reset |
| --- | --- | --- | --- |
| Confirmed by | The switch, on the LCD or in the web editor | LCD dialog | LCD dialog |
| Status in `/v1/state` | `sensors.pm25.pm25_run` and its status | `co2_service`: run, phase, time left, error | `tvoc_reset_run`, then the TVOC startup countdown |
| Cancel | Turn the switch off | Clear `co2_calibrate` before the write | Not possible after confirmation |
| Collector restart | Starts the sensor again | The request is adopted and never run | A new run is carried out once |
| Settings reset | Run increases, the sensor is on | Run kept, request cleared | Run kept |
| Backup restore | Run increases if the sensor was off | Not included | Not included |
| Panel without the field | Run 0 | No request | Run 0, which is only recorded |
| Collector without the status | No restart check | The page is not offered | The page is not offered |

After lost preferences, the panel numbers the next TVOC reset above the run the collector reports.

### MQTT, clock and power requests

| Operation | Request | Applied by | Status |
| --- | --- | --- | --- |
| Change the MQTT profile | Panel replaces `mqtt.json` with a new `revision` | Collector, within its 2 s check | `/health`: `mqtt_profile_pending`, `mqtt_profile_error`, `mqtt_revision` |
| MQTT connection | None, the collector reconnects by itself | Collector | `/health`: `mqtt.connected` and the last [`mqtt.error`](station/docs/MQTT.md) |
| Set the date by hand | Panel answers `clock.offer` with one `clock.request` | Collector, after checking the archive and the clock twice | `clock.result` |
| Confirm a DHCP lease | None, the DHCP hook writes `clock.lease` | Supervisor's network thread | The marker is empty while the lease is unconfirmed |
| Shut down | One `shutdown.request` with the ticket from `shutdown.token` | Collector saves a checkpoint, the launcher controls power | The ticket disappears once the request is accepted |

The names, the ticket format and the clock file version come from [device_paths::session](platform/device-paths/src/session.rs). Each side keeps its own file checks and its own list of markers that end a session.

### Simulator coverage

**Current.** The [collector simulator](API.md#collector-simulator) serves `/health`, `/v1/state`, `/v1/settings` and the basic 24-hour and 30-day history routes. It uses virtual time and reports `simulated: true`. Service fields differ. History requests using `/display/` or calendar parameters return HTTP 404. The web preview generates its own data.

**Target.** Run the same measurement rules against controlled inputs in the simulator and the physical collector.

**Invariants.** Equivalent inputs must produce equivalent readings for shared scenarios. Keep intentional differences explicit and test device-only routes against the physical server implementation.

## Timing and resource limits

When [clock trust is lost](station/docs/STATION.md#clock-failure-during-polling), keep polling and computing sample age from monotonic time. The display can show fresh readings while MQTT reports unavailable channels. Resume dated recording only after the collector validates UTC. Leave missed quarters empty.

The collector already uses independent polling runners, timestamped observations, and a shared feed. Preserve this pattern when introducing new services. A slower Wi-Fi request, weather source or rendering callback should have its own bounded operation with a terminal outcome. Process the outcome through the owning service. Release resource ownership when work completes, is canceled or the process exits.

The device has limited RAM and NAND. Use the existing measured [hardware characteristics](HARDWARE.md), [service measurements](station/docs/STATION.md) and [GPU comparisons](panel/docs/COMPARE.md) as the reference when evaluating an architectural change. Measure the combined firmware and its representative workload on the same target before adding a service process or a runtime. Keep flash writes bounded, including logs, while preserving the durability required by the archive and update protocol. The existing [air-journal](crates/journal/) is the starting point for diagnostics.

## Own screens

A screen is a module of the panel, compiled into the firmware. There is no plug-in format and no interpreter: each would be a second interface to keep compatible, and an interpreter would also need its own process and limits on a device with 256 MiB of RAM. A person who wants another screen changes the sources, works in the [desktop preview](panel/tools/desktop/) and builds the firmware, as the [guide](https://dremchee.github.io/local-air/develop) shows.

### Add-on processes (prototype)

An update replaces the panel together with such a screen, so the simulator also tries a screen that stays outside it. An add-on is a program in Rust built with [air-addon](crates/addon/). It gets touches, readings, the local time and the forecast on stdin, and the last day of each sensor when its manifest asks. It returns on stdout a list of what to draw: texts, shapes, pictures of its own, clipping and fragment shaders, which the panel computes on Mali and [the simulator](panel/tools/shaders/) on the OpenGL of a Mac. The panel draws them with its own fonts, so an add-on holds only its own code, without egui or fonts. The controls of the firmware's pages (rows, buttons, segments, dialogs, lists and the layout) are built from these commands in `air_addon::ui`, so the panel does not know them. When it starts it declares its screens, a screensaver and settings (toggles and choices). Settings get one Add-ons tile, which lists every add-on that has screens or settings. The panel draws their rows itself, scrolling them after six, and its screensaver is one more choice in the list of screensavers, kept in the preferences of the panel. The panel keeps the settings of the add-on in a file next to it. The add-on may keep a file of its own. The panel keeps the title and Back, and a crash or a hang leaves it running. The messages have their own versioned format, so an update of the panel does not break an installed add-on. A panel does not run an add-on of a newer version: 0.2.14 speaks only version 1. [Add-ons](site/content/addons.md) describes the library for those who write one. The panel runs any number of add-ons within 48 MB for all of them, each as a process with a [host](panel/src/services/addon.rs) of its own. On the CGS1 they are the programs `addon` in the folders of `/data/.local-air/addons/`, next to their settings and data. The panel looks for new and removed folders once a second and starts a program again when it changes. It counts the resident memory of each process and the pictures it keeps for it, and stops the add-on that overflows the shared budget. An update keeps the folders.

`make emulator` builds the [test add-on](crates/addon/examples/pulse.rs) and runs it: open it from Add-ons in Settings or the **Project** tab, which also opens its places and changes its settings. **Project → Open…** takes the folder of a cargo project. An empty folder gets a [first add-on](panel/tools/desktop/template/main.rs), which depends on `air-addon` only. The simulator builds the project, runs it and builds it again after every change. A failed build shows its errors in **Logs**. The computer needs Rust from rustup. A new project pins the version of this repository in `rust-toolchain.toml`. An add-on with `home` in its manifest also draws a page of the home screen, left of the clock and weather summary, below the status line. Like the summary it needs a trusted clock. With four home pages the panel draws every page during a swipe instead of using its page cache; on the CGS1 this has to be measured.

**Device → Connect** shows the monitor on USB: its readings and history on the display, facts about it, its journals under **Logs** and the installed add-ons, which can be removed. The project keeps running and sees the readings of the monitor. All else is only read.

**Project → Package → Package to a file** builds the add-on for the CGS1, a static ARM program, and packs it with a `manifest.json` into `NAME.addon` in the project folder. **Package and upload** also puts it on the monitor over USB, which needs a panel that runs add-ons. The program and its description replace the installed ones only when both have arrived. The list offers it only while the window is connected to a monitor that answers, else it offers to connect. [Notices](panel/tools/desktop/src/notice.rs) in the corner of the window tell about the connection, builds, packages and removed add-ons.

The window around the display is built from [components of its own](panel/tools/desktop/src/kit.rs): buttons, lists, sliders, tabs, notices. The ones of the display in `air-ui` are made for a finger, so the two share only the colors of buttons and states. `kit/theme.rs` holds every color and size, and `Column` puts the blocks of a tab one under another, so a tab in `sidebar/` says what stands in it and not where. A new control starts as a component there and not as drawing code in a tab.

The simulator opens the chosen folder again at the next start. `LOCAL_AIR_ADDON=/path make emulator` opens another folder or a program. People who only write add-ons use the [packaged simulator](docs/RELEASE.md#simulator) of a release, without this repository.

The add-on library keeps separate histories for Home and Settings. On inner pages both views use the same `Draw::Page` and `Touch::Back` messages. The panel checks the visible home add-on at touch-down. A right swipe goes back one level and paging resumes at the root. Run `cargo test --locked --offline -p air-addon -p air-display --lib home_` to check route isolation, swipe direction and ownership with multiple add-ons.

An inner page starts the panel's 220 ms transition when its first frame arrives. The panel uses the selected page effect and keeps the top status line still on Home. Protocols 1 and 2 identify inner pages by title. Use distinct titles along a path so that the panel can tell a new page from a redraw and recognize returns from custom Back buttons. The first frame after a view switch, neighboring home pages and the keyboard do not start a second transition. Run `cargo test --locked --offline -p air-display --lib ui::addon` to check the three effects, the status line and reply handling.

The [home input example](crates/addon/examples/home_input.rs) opens the system keyboard after a tap. The panel test checks that Back discards the edit and that submitting returns to the same add-on even when another home page disappears. Run it with the screen, settings and screensaver tests.

```sh
cargo build --locked --offline -p air-addon --examples
cargo test --locked --offline -p air-display --test addon -- --ignored --test-threads 1
cargo test -p local-air-preview an_empty_folder -- --ignored
```

## Compatibility and development

- Preserve documented sensor values, units and [stored orders](docs/SENSORS.md), the existing history format, MQTT topics, and the web API during structural migration.
- Keep the two firmware targets, the installer format, signatures, trial activation, rollback, and the existing installation paths compatible. Use the documented compatibility behavior when the collector and panel versions differ during a trial.
- Make changes in small reviewable slices and test the behavior at the affected boundary. Use `cargo xtask check PACKAGE` and focused tests during development. Run the broader host suite when responsibilities or contracts cross crates. Device-specific changes require the appropriate ARM and simulator checks.
- Keep architecture decisions here, migration task status in the [migration plan](docs/ARCHITECTURE-MIGRATION.md), and product work in [PLAN.md](PLAN.md). Existing protocol and format documentation is authoritative for the corresponding contracts.
