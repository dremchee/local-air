# Architecture migration plan

This backlog applies the six groups in [ARCHITECTURE.md](../ARCHITECTURE.md) to the existing workspace. ARCH-06 and ARCH-07 are partly implemented. An unchecked task can contain working code. Mark it complete only after verifying its acceptance criteria.

The [product roadmap](../PLAN.md) tracks functionality and acceptance on real devices. Architectural migration can proceed in small slices while release validation continues. Device reliability takes priority when the two activities conflict.

## Working through the plan

1. Pick one ready operation from **Remaining work**. Check **Already implemented** against the current tree, read [RULES.md](../RULES.md) and identify the applicable [ownership and invariants](../ARCHITECTURE.md#resource-ownership).
2. Run the focused tests before changing behavior. If a case is missing, capture the current behavior in a test first. Reuse an existing fixture where possible.
3. Make one runnable change, then rerun the affected tests before continuing. Use the existing types and interfaces. Add a crate or runtime component only for a demonstrated need.
4. For partial work, update **Already implemented** with the verified result and leave the next step in **Remaining work**. At completion, check **Acceptance** and report files, checks, compatibility assumptions and pending device work. Keep detailed results in the component documentation.

For concurrent agents, assign tasks with disjoint module boundaries. Coordinate before touching shared message types, persistent formats, Cargo manifests, the launcher, or the supervisor. Changes to Wi-Fi ownership, settings reset, history writes, and OTA recovery need to be reviewed as coordinated migrations because these functions share device state.

Track architecture decisions in [ARCHITECTURE.md](../ARCHITECTURE.md). Track implementation status here. Keep commit history and detailed measurements in the component documentation or commit messages, following [CLAUDE.md](../CLAUDE.md).

## Verification commands

Run the examples from the repository root with the documented toolchain and dependencies. Test filters should select the relevant tests and produce a nonempty result. Update a filter if a task moves the corresponding tests.

| Scope | Command |
| --- | --- |
| Collector type check | `cargo xtask check air-service` |
| Panel type check | `cargo xtask check air-display` |
| A Rust package or module | `cargo xtask test PACKAGE FILTER` |
| Targeted unit suite | `cargo test --locked --offline -p PACKAGE --lib FILTER` |
| Full host checks | `make check` |
| ARM target checks | `cargo xtask arm-check` |
| Combined host and ARM checks | `make check-all` |
| Offline desktop navigation | `make preview-check` |
| Virtual device | `make stand-check` and `make stand-runners` |
| Installable binaries | `make firmware` |
| Installer and source packaging | `make installer` and `make source` |

`make check` uses Nextest when installed and includes shell, documentation and web checks. [Host coverage](../tools/check.sh) depends on the platform. Outside macOS the script runs a limited panel suite. Run the specific panel tests required by the task on a supported host. Use focused tests after each change and broader checks at shared boundaries. Reserve firmware builds for hardware trials and packaging. See the [development guide](DEVELOPMENT.md).

## Order of work

| Phase | Result | Prerequisites |
| --- | --- | --- |
| 0. Baseline | Verified contracts, ownership and current costs | ARCH-01 establishes the reference. ARCH-02 is independent. |
| 1. Platform | Hardware selection and adapters with existing driver behavior | ARCH-01 |
| 2. Core | Shared measurement rules and stable storage/API contracts | ARCH-01, Platform contracts as needed |
| 3. Services | Explicit resource ownership, starting with Wi-Fi | ARCH-01 and the contracts used by each operation |
| 4. Interface and Extensions | LCD and web adapters, compatible add-on contracts | Relevant client and service contracts. ARCH-17 is optional. |
| 5. Simulator and validation | Repeatable parity and failure scenarios for each migrated boundary | ARCH-18 runs alongside the work. ARCH-19 validates each completed boundary. |
| 6. Repository layout | Physical organization that reflects the stabilized logical groups | Verified migrations for the groups being moved |

Follow task prerequisites for the affected operation. Start ARCH-18 from an existing contract before changing it. Validate each group with ARCH-19 before moving its files in ARCH-20. Neither test scheduling (ARCH-02) nor the optional Lua runtime (ARCH-17) blocks unrelated work.

## Phase 0 — Baseline and compatibility map

### ARCH-01 [x] Verify current boundaries

**Already implemented.** The root [workspace](../Cargo.toml), [device configuration](../device.toml) and [ownership table](../ARCHITECTURE.md#resource-ownership) match the code. The table now covers every process that writes shared device state. The [sensor request rules](../ARCHITECTURE.md#sensor-requests) and [state fields](../API.md#get-v1state) follow the collector.

**Reference.** Compare later steps with these results, using a checkout that no other task is editing.

| Environment | Command | Result |
| --- | --- | --- |
| Host (macOS) | `make check` | Passes. Seven tests are skipped because they need public internet, a CGS1 on USB or the stand. |
| Host (macOS) | `make preview-check` and the ARCH-08 archive round trip | Pass |
| ARM type check | `cargo xtask arm-check` | Passes for `armv7-unknown-linux-musleabihf` (`air-service`) and `armv7-unknown-linux-gnueabihf` (`air-display`) |
| Virtual device | `make stand-check` | Passes for sensors, LCD, touch, both history windows and the flip clock |
| Virtual device | `make stand-runners` | Passes, including the supervisor tests since ARCH-02 |
| Physical device | [Recorded load and memory measurements](../panel/docs/COMPARE.md#load-with-the-display-off) | Not repeated for this task. Measure again when a change affects runtime cost. |

**Existing failures.** None. The supervisor tests used to fail under QEMU because their fixtures allowed less time than their shell commands needed. ARCH-02 fixed the fixtures.

**Gaps for later tasks**

| Gap | Current safeguard | Task |
| --- | --- | --- |
| Four independent sources publish `shutdown.request` | One-use session ticket and exclusive creation | ARCH-12 |
| The panel and the browser USB updater both stage a pair and publish `ota/install` without a shared lock | Marker checks before staging. The dispatcher verifies the pair against `candidate` before activation. | ARCH-13 |
| The maintenance slot for updates, backup and restart exists only in the panel process | Durable markers and the session files | ARCH-13, ARCH-14 |
| The collector and panel both write the history database | SQLite locking. The collector defers a busy quarter, and the panel reports a conflict. | ARCH-08, ARCH-14 |
| An older trial panel drops `display.json` fields it does not know when it saves | The collector only records a lower TVOC run without starting a reset | ARCH-15 |

**Acceptance.** The boundary mapping identifies a current owner or an existing coordinated handoff for each resource. Existing failures are recorded separately from migration regressions. The reference result distinguishes host, ARM, virtual device, and physical-device observations.

### ARCH-02 [x] Improve the reproducibility of focused scenarios

**Already implemented.**

- The [supervisor fixtures](../station/src/supervisor/appliance/tests.rs) allow 3 s without a heartbeat, so a healthy child has time to start several processes under QEMU. The device limits in `BOARD` are unchanged.
- Each [Wi-Fi restore](../tools/appliance/src/tests/wifi_restore.rs) scenario is a separate test and runs in every available shell.
- Each [supervisor guard](../tools/diagnostics/tests/cli.rs) has a separate test for `sh` and `dash`. A failure names the shell and the scenario. `sh tools/run.sh check-battery dash` runs one guard in one shell.
- The [guard fixtures](../tools/diagnostics/src/guards/) wait for a blocked child to publish its PID before the simulated timeout expires. The child is still a real process that the guard must kill.
- Stub executables are shared between scenarios through hard links, because macOS scans every new executable file.
- [Nextest](../.config/nextest.toml) starts the slowest shell integration tests first.

**Verification.** `make stand-runners` runs the station library suite on emulated ARM. `cargo xtask test cgs1-appliance wifi_restore` and `cargo xtask test cgs1-diagnostics supervisor_guards` select all the separated cases. On a busy Mac, these two groups took 42 s before the split and 20 s after it. Removing the poll limit from the display probe makes `display_return_sh` fail in the `blocked ioctl` scenario.

**Acceptance.** Every original scenario still runs in both shells when they are available. The tests identify the failing scenario. The supervisor tests pass natively and under QEMU, both in sequence and in parallel.

## Phase 1 — Platform

### ARCH-03 [x] Consolidate the hardware profile and capability detection

**Prerequisite.** ARCH-01.

**Already implemented.**

- [HARDWARE.md](../HARDWARE.md#early-cgs1-with-sensirion-scd30) lists the differences between the S8 and SCD30 boards, including calibration support.
- The [vendor definitions](../platform/device-paths/src/vendor.rs) hold the CO₂ selector and the driver rule. They stay separate from the installation paths in `device.toml`.
- `Board` in the collector's [hardware module](../station/src/live/hardware.rs) checks the selector, drivers and power nodes. It returns one `Hardware` result with the CO₂ sensor and its calibration support. Startup, the CO₂ adapter, session checks and the published `co2_service` use this result.
- UART and attribute ownership checks remain in the [port probe](../station/src/live/probe.rs). The PM2.5 worker still checks its own [board wiring](../station/src/live/particles.rs) before changing power.
- The panel's About page shows the sensor name from the factory selector, because it also works without a collector.

**Verification.** `cargo xtask test air-service live::hardware` detects virtual boards in a temporary directory. `cargo xtask test cgs1-appliance shell_checks_accept` runs the installer and boot guard checks on the same set of boards as the Rust rule. Run `cargo xtask arm-check` after changes to device code.

**Acceptance.** Both CO₂ variants and unsupported, ambiguous and conflicting configurations are covered. Without the SCD30 calibration files, the collector does not publish `co2_service`, and the panel offers no calibration. The installer, boot guard and collector accept the same boards. SCD30 detection has been tested only with simulated files, see the [hardware notes](../HARDWARE.md#early-cgs1-with-sensirion-scd30).

### ARCH-04 [x] Clarify the physical sensor boundary

**Prerequisite.** ARCH-03.

**Already implemented.**

- `Probe` in the [independent runners](../station/src/live/direct/runner.rs) is the observation boundary. It carries the measurement time and the typed result or error of one channel. Processing, freshness and history after it do not depend on the source.
- `Runners::spawn` accepts any source. `Runners::start` supplies the production sources and takes the `Board` from ARCH-03, so a test can run them on virtual driver files. No additional trait is needed.
- Decoding and calculation live in the [sensor protocol modules](../station/src/sensors/) for S8, SCD30, SHT3x, SGPC10 and PM2.5. They work on bytes or text. Serial transport is separate in `uart`, and the [CO₂ adapter](../station/src/live/co2.rs) owns the SCD30 attribute files.
- The CO₂ adapter also routes a calibration step to the S8 or SCD30. The runner no longer distinguishes the two.
- The diagnostic recorder and the runners read the climate sample and the device state through one function.

**Verification.** `cargo xtask test air-service sensors::`, `cargo xtask test air-service live::` and `cargo test --locked --offline -p air-service --test serial`. `production_runners_isolate_driver_faults_and_recover` runs the production sources on a virtual SCD30 board with a blocked, a damaged and a never-ready driver. `make stand-runners` covers delays, hangs and the quarter boundary on ARM. Run `cargo xtask arm-check` after changes to device code.

**Acceptance.** Sensor values, timing, freshness and error behavior are unchanged. A hung or slow sensor cannot stall independent channels. Faults can be injected into the driver files or directly as a `Probe`. Real-device sample comparisons remain part of the corresponding hardware acceptance work in [PLAN.md](../PLAN.md).

### ARCH-05 [x] Keep display and device integration behind a focused interface

**Prerequisite.** ARCH-01. Independent of ARCH-04 when edits stay within the panel.

**Already implemented.** [Panel device integration](../panel/src/device/) supports the [GPU backend](../panel/src/ui/gpu.rs) and software fallback. The [desktop preview](../panel/tools/desktop/) exercises the UI. See [GPU documentation](../panel/docs/GPU.md). [App](../panel/src/app/state.rs) holds readings, history, battery, power supply and Wi-Fi link state. The panel loop owns `App` and passes it to `Egui::render` for each frame. `Egui` holds rendering resources and drops cached home cards when the `App` revision counter changes. Touch input, `App` and the page [lists](../interface/air-ui/src/widget/list.rs) use the [geometry types](../interface/air-ui/src/geometry.rs) of `air-ui`, and only painting code converts them to egui. The state and touch handling of every page, including the settings, Wi-Fi, MQTT and package editors, are in [app](../panel/src/app/). [ui](../panel/src/ui/) paints the pages.

Rendering decisions stay in the shared library: [App](../panel/src/app/system.rs) decides when the clock, brightness or screensaver needs a new frame, and [Lcd](../panel/src/ui/gpu.rs) decides when a failed output is held. Device code opens and checks the [touchscreen](../panel/src/device/panel/input.rs), power button, [backlight](../panel/src/device/panel/backlight.rs) and [DRM card](../panel/src/device/panel/display.rs). The unsafe driver bindings are in the [EGL and GBM adapter](../panel/src/device/panel/gpu/egl.rs), and its [GLES calls](../panel/src/device/panel/gpu/gles.rs) check buffer sizes and indices. The renderer, transitions and GPU benchmark contain no unsafe driver calls.

On a CGS1, `sh scripts/gpu-bench.sh --verify` matched all 58 frames drawn through the GLES adapter with the software renderer. Frame times from `--rows` stayed within the spread of the [earlier measurements](../panel/docs/GPU.md#settings-rows).

**Verification.** `cargo test --locked --offline -p air-display --lib ui`, relevant GPU and input tests, `make preview-check`, and `cargo xtask arm-check`. Compare rendering performance on the physical display when the renderer path changes.

**Acceptance.** LCD and preview exercise the same interface state and rendering decisions. Software fallback remains valid. Existing touch, screen transitions, sleep/wake, and renderer recovery behavior remain covered.

## Phase 2 — Core

### ARCH-06 [x] Define shared domain observations and state transitions

**Prerequisites.** ARCH-01 and the observation boundary from ARCH-04 for any physical reader changes.

**Already implemented.**

- The [shared state module](../core/air-sensors/src/state.rs) defines `Reading`, `Sensors`, `Status` and the age limit. `Reading::expired` is the rule behind the [live feed](../station/src/live/feed.rs), the PM2.5 worker, quarter history and `fresh_value`. Units come from the sensor registry on both paths.
- The [lifecycle rules](../station/src/lifecycle.rs) decide the TVOC start interval on both paths. The PM2.5 stream and the [simulation](../station/src/simulation/) share the channel monitor.
- `State::snapshot` in the feed takes the time as an argument. The [parity tests](../station/src/live/feed/parity.rs) give the feed and a simulated channel the same attempts and compare value, raw value, age, sample time and counters every 100 ms. They cover success, failure, expiry, recovery, a reader that stops, warm-up and an untrusted clock. A PM2.5 test adds switching off.
- Two status differences are intentional and described in [SIMULATION.md](../station/docs/SIMULATION.md): the number of misses before the first fault, and `abnormal` instead of `stale` after a failed read. Neither path shows a number in these states.
- [Offsets](../core/air-offsets/) never change a snapshot. The archive and the clients apply them to the published value, so they do not affect age or availability.

**Verification.** `cargo test --locked --offline -p air-sensors`, `cargo test --locked --offline -p air-offsets`, `cargo test --locked --offline -p air-service --test lifecycle`, `cargo test --locked --offline -p air-service --lib live::feed`, `cargo test --locked --offline -p air-service --lib live::particles`, `cargo test --locked --offline -p air-service --test simulation`, and `cargo test --locked --offline -p air-service --test state_contract`.

**Acceptance.** Identical domain inputs produce equivalent results at the relevant live and simulation boundaries. Public sensor names, JSON fields, units, stock-formula corrections, and documented differences between the live and virtual APIs are preserved. Time-sensitive behavior can be checked using controlled timestamps.

### ARCH-07 [x] Stabilize the snapshot and client contracts

**Prerequisite.** ARCH-06.

**Already implemented.**

- [StationState](../core/air-sensors/src/state.rs) decodes v1 snapshots once, before [panel caching](../panel/src/app/live.rs). The LCD and the [web overview](../panel/src/web/readings.rs) use that decoded state.
- MQTT publishes from the collector's typed readings through the same freshness rule. Its topics, Home Assistant fields and the Qingping packet stay in the [MQTT adapters](../station/src/mqtt/). [Add-on](../extensions/air-package/) reading keys come from the sensor registry. No further parsing is worth merging.
- [Contract tests](../station/tests/state_contract.rs) pin the v1 field names and cover live, simulated and older packets, missing channels and unsupported versions. A panel older than the collector ignores unknown fields and channels. A newer panel accepts a packet without any single optional field. Only `version`, `now_ms` and `sensors` are mandatory. The simulator scenarios never publish a number that is not powered, collecting and fresh.

**Verification.** Run `cargo test --locked --offline -p air-service --test state_contract` and `cargo test --locked --offline -p air-display --lib app::live`. For HTTP changes run `cargo test --locked --offline -p air-service --bin air-service server::physical` for the [device routes](../station/src/server/physical/) and `cargo test --locked --offline -p air-service --test service` for the simulator. For web changes run `cargo test --locked --offline -p air-display --lib web` and `make web-check`.

**Acceptance.** Existing `/v1` and web API clients, MQTT discovery and add-on reading keys remain compatible. Missing channels and stale or old snapshots fail safely. A panel-only trial retains normal sensor recording and the supported rollback path. Release 0.2.9 and the migrated code pass `stand --check` in both combinations on the simulated CGS1, with an older panel on a newer collector and the reverse. A trial of mixed versions on a device has not been run.

### ARCH-08 [x] Clarify the history and persistence boundary

**Prerequisite.** ARCH-06.

**Already implemented.**

- The [collector archive](../station/src/history/archive.rs) owns [LAH1 recording and crash recovery](../station/docs/STATION.md#verifying-recovery-after-an-interrupted-write). The [panel](../panel/src/services/backup/history.rs) imports missing quarters under the [backup protocol](OTA.md#backup). The [operations table](../station/docs/STATION.md#history) names the owner and access mode of each read and write.
- Both programs take the format from [air_sensors::archive](../core/air-sensors/src/archive.rs): identifier, version, slot, tolerance, retention, size limit, accepted dates and channel order. Durability settings stay with each writer because they differ on purpose.
- Import recovery has [interruption tests](../panel/src/services/backup/tests/power.rs) for every step. `an_import_never_disturbs_an_active_recorder` imports into an archive that the real recorder keeps open.
- [Simulator storage](../station/docs/STORAGE.md) is a separate contract. Moving the import to the collector is ARCH-14.

**Verification.** Run `cargo test --locked --offline -p air-service --test history`, `cargo test --locked --offline -p air-service --lib history` and `cargo test --locked --offline -p air-display --features reset-sim --lib services::backup`. Confirm that [the real archive round trip](../panel/src/services/backup/tests.rs) (`actual_station_archive_round_trip_includes_display_corrections`) ran. It compares raw and corrected day and month views and requires `reset-sim`.

**Acceptance.** Existing databases and backups pass the same queries and imports. Tests cover gaps, quarter-hour boundaries, corrections, repeated imports, recorder checkpoints, and interrupted transactions. Changes to durable formats require an explicit compatibility design and its own migration tests.

## Phase 3 — Services

### ARCH-09 [x] Document service ownership and client operations

**Prerequisite.** ARCH-01.

**Already implemented.**

- The [ownership table](../ARCHITECTURE.md#resource-ownership) maps the [supervisor](../station/src/supervisor/), [collector API](../station/src/server/physical/) and [panel services](../panel/src/services/).
- [Wi-Fi operations](../station/docs/NETWORK.md#operations-and-owners) list the owner, lock, commit point, result and time limit of each operation, with its failures, cancellation and recovery.
- [Sensor requests](../ARCHITECTURE.md#sensor-requests) list confirmation, status, cancellation and restart rules, and what reset, restore and a panel or collector of another version do.

Other operations are documented by the task that changes them: ARCH-12 for MQTT, clock and power, ARCH-14 for backup and updates.

**Acceptance.** The operation has one documented authority and an explicit handoff for current shared access. Its client task can proceed independently of unrelated service reviews.

### ARCH-10 [x] Introduce the Wi-Fi service contract and client adapter

**Prerequisite.** ARCH-09.

**Already implemented.**

- The [contract](../services/air-wifi/src/contract.rs) covers scan, connect, use saved, forget and reconnect. The client asks what the session supports. An operation is refused as busy or unsupported, or it ends in exactly one result. Status is the typed `Observation`.
- The [panel](../panel/src/device/panel/wifi.rs) uses the contract for every user operation. The implementation still runs in the panel process, with the same lock and markers.
- A client that goes away cancels its operation. Malformed names and passwords fail before any radio command.

The endpoint between processes belongs to ARCH-11: negotiation through a restricted session endpoint, bounded messages, checks of identity and session lifetime, and protected credentials. Collector HTTP stays read-only, and web authentication and device confirmation stay as they are.

**Verification.** `cargo test --locked --offline -p air-wifi`, `cargo test --locked --offline -p air-display --lib services::wifi`, `cargo test --locked --offline -p air-service --lib supervisor::wifi`, and `cargo test --locked --offline -p cgs1-appliance --lib tests::wifi`.

**Acceptance.** The same UI operations proceed through the new interface and preserve result, cancellation and credential behavior. Mock requests verify malformed input, unsupported operations, timeouts, competing operations and loss of a client. Network names and secrets remain absent from diagnostics and logs.

### ARCH-11 [ ] Migrate Wi-Fi resource ownership to the supervisor in slices

**Prerequisites.** ARCH-10 and verified test profiles from ARCH-03 if a board-specific path changes.

**Already implemented.** The [supervisor](../station/src/supervisor/wifi.rs), [panel adapter](../services/air-wifi/src/station.rs), [profile store](../services/air-wifi/src/store.rs) and [boot script](../station/scripts/appliance/appliance-wifi.sh) coordinate through `wifi.lock` and recovery markers. [Settings reset](../panel/src/services/wifi/mod.rs) also clears saved networks. The whole driver is the shared crate [air-wifi](../services/air-wifi/).

The supervisor runs connect, saved-profile selection, forget, reconnect and the recovery when a panel starts. The panel asks for them through a [socket](../services/air-wifi/src/service.rs) in the private session directory, and closing the connection cancels the operation. Without the socket, or when the request is refused, the panel runs the operation itself. This covers a trial panel under an older supervisor and an older panel under a new one. The host tests cover results, cancellation, a lost panel, refusal, commit or rollback with a simulated radio, and a settings reset that a panel restart interrupts before and during the file changes.

The supervisor publishes what it sees of wlan0 in [`wifi.status`](../platform/device-paths/src/session.rs), and the panel uses a current report of a working connection. The panel still asks wpa_supplicant for the signal strength, for a connection in progress, and in a session of an older supervisor. An older panel ignores the file. The host tests cover both sides. The effect on CPU load and on the delay before a lost network shows still has to be measured on a test CGS1.

**Verified on a CGS1** with a second access point: a join, the return to the saved network, forgetting the network, the return after a rejected password, and leaving the page two seconds into a join. The return to the previous network took up to 13 s. The collector and the panel kept running, and the panel journal shows that the panel did not run the joins itself. A newer panel started from RAM next to the installed supervisor also runs, shows the link and finds networks.

The settings reset stays with the panel. It clears the saved networks and the preferences in one transaction with a [single journal](../panel/src/app/reset.rs), so an interrupted reset is either completed or undone as a whole. Two processes would need two journals. Recovery on a cold boot also runs before the supervisor's service exists. The panel holds `wifi.lock` during the reset, so it never overlaps with an operation of the supervisor.

**Remaining work**

- During the regular acceptance of the next release, look at three things on the device. They need no session of their own:
  - The list of networks opened right after a cancelled join. The search timed out there after 12 s, because the supplicant dropped a scan requested while it rejoined the previous network. The panel now repeats the request, and a host test covers it.
  - The join records in `supervisor.log`. The tested build did not start this journal in `--appliance` mode.
  - A panel restart during a connection, which the host tests cover with a lost panel.
- Keep the supported stock configuration format, unknown network blocks, static IP behavior, DHCP lease semantics and rollback compatibility in every later change.
- Exercise a mixed-version panel trial and restart before deleting the legacy implementation. Advertise only supported operations in a valid session.

**Verification.** Re-run ARCH-10 tests, including `tests::wifi_restore`. ARCH-02 is optional. For the settings reset run the focused reset and Wi-Fi checks in ARCH-14. Check ARM targets, replay production profile fixtures, then follow [network acceptance](../station/docs/NETWORK.md) on a test CGS1 before release.

**Acceptance.** The supervisor is the single authority for live Wi-Fi mutations under the new negotiated contract. The settings reset is the one exception. Scanning, association, cancellation, forgetting, reboot recovery, profile preservation and lease renewal retain their behavior. A disconnected or slow network cannot postpone the collector's independent polling. Legacy trial combinations retain their documented compatible behavior.

### ARCH-12 [x] Clarify MQTT, clock and power service contracts

**Prerequisite.** ARCH-09.

**Already implemented.**

- [Requests and status](../ARCHITECTURE.md#mqtt-clock-and-power-requests) for each operation name the side that writes, the side that applies and where the result appears. No operation changed its owner.
- The collector applies [MQTT profiles](../services/mqtt-profile/) to its [publisher](../station/src/mqtt/) and reports the applied revision apart from the connection. Rejected authentication and a broker outage have separate errors.
- The collector validates the [clock](../station/src/live/clock.rs) and the network thread owns lease validity. RTC access stays with the collector and the launcher.
- Manual and low-battery [shutdown](../station/src/supervisor/shutdown.rs) share one ticket. The panel and the collector take its format and the [session file names](../platform/device-paths/src/session.rs) from one place.

**Verification.** For each affected row, append each test selection separately to `cargo test --locked --offline -p air-service`. Include relevant panel tests and ARM checks for device operations.

| Operation | Test selection | Acceptance |
| --- | --- | --- |
| MQTT | `--lib mqtt`, `--test service`, `--bin air-service server::physical::mqtt_settings` | Distinguish saved and applied revisions. A broker restart or invalid profile cannot stall polling or publish fresh data through a superseded profile. |
| Clock | `--lib live::clock`, `--lib history::archive` | While UTC is untrusted, age advances monotonically, polling continues and undated samples remain unavailable to MQTT. Resume recording after validation without filling missed quarters. |
| Power | `--lib supervisor` | Manual shutdown needs LCD confirmation. Automatic shutdown needs verified discharge in permanent mode. Neither proceeds without a valid ticket, confirmed checkpoint and final launcher checks. |

**Acceptance.** Each changed operation satisfies its row independently. Keep the existing authority for all other operations.

### ARCH-13 [x] Make update and recovery requests explicit

**Prerequisite.** ARCH-09.

**Already implemented.**

- [Stages of an update](OTA.md#stages-of-an-update) name who acts, what is durable and what an interruption leaves. The panel reads them as one [typed state](../panel/src/services/ota.rs), and the web API keeps the same names.
- The [panel service](../panel/src/services/ota.rs) verifies the signature, sequence, both images, session, power and storage again after [LCD confirmation](../panel/src/services/online/lcd.rs). The [manager](../station/scripts/appliance/appliance-ota.sh.in) and [watcher](../station/scripts/appliance/appliance-ota-watch.sh.in) stay outside the replaceable pair.
- `an_attempt_keeps_one_outcome_and_blocks_every_other_change` covers replay and competing changes at each stage. Settings reset and backup check the same journal.

Upgrades and power interruptions on a device have not been run.

**Verification.** Run `cargo test --locked --offline -p air-display --lib ota`, `cargo test --locked --offline -p cgs1-appliance --lib tests::ota`, `cargo test --locked --offline -p air-service --lib supervisor::appliance`, `cargo xtask arm-check` and the local package/signing checks in [RELEASE.md](RELEASE.md). Include the full appliance suite when changing boot scripts. Use the test device for physical upgrades and interruptions.

**Acceptance.** An interrupted update retains a recoverable verified pair and rejects replay. A failed trial display returns to the base panel without spending its restart allowance. One base failure leaves the collector recording. A second within 120 seconds or loss of the collector ends the session. A responsive collector saves a checkpoint.

### ARCH-14 [x] Coordinate history import and settings recovery through their owners

**Prerequisites.** ARCH-08 and ARCH-09.

**Already implemented.**

| | Writer | Recovery on cold boot | Recovery on a panel restart |
| --- | --- | --- | --- |
| [Backup import](../panel/src/services/backup/) | Panel, in one [SQLite transaction](OTA.md#backup) | Base panel with `--recover-settings` | Panel, before it reads preferences |
| [Settings reset](../panel/src/app/reset.rs) | Panel, under `wifi.lock` | Base panel with `--recover-settings` | Panel, under `wifi.lock` |

- The panel stays the writer. Moving the import to the collector would add a request between processes to a recovery that must also work before the collector starts.
- The [supervisor](../station/src/supervisor/appliance/reset.rs) starts recovery before Wi-Fi and the collector. It requires a clean exit and no markers, and blocks startup on conflicting, damaged or remaining markers, failure or timeout.
- A reset and a restore each check the other's marker on disk, so both cannot be pending. A reset also needs a supervisor that can recover it and no update in progress.
- Validation and physical confirmation stay in the interface. Run counters advance once, however often recovery repeats.

If ARCH-11 moves the Wi-Fi profiles to the supervisor, it must keep this order and repeat the reset tests.

**Verification.** For reset run `cargo test --locked --offline -p air-display --lib app::reset` and `cargo test --locked --offline -p air-display --lib services::wifi`. For import run `cargo test --locked --offline -p air-display --features reset-sim --lib services::backup` including the ARCH-08 round trip. For both run `cargo test --locked --offline -p air-service --lib supervisor::appliance::reset`. Include process interruption tests and track physical power-loss acceptance in [PLAN.md](../PLAN.md).

**Acceptance.** Repeating recovery preserves existing measurements, approved settings, offsets and calibration without advancing run counters twice. Verify cleared networks stay cleared after interrupted reset, invalid markers block startup, and stock rollback remains available. Record the final writer and recovery owner.

## Phase 4 — Interface and Extensions

### ARCH-15 [x] Keep UI state and service adapters distinct

**Prerequisites.** Use ARCH-07 for snapshot consumers, ARCH-09 for sensor operations and ARCH-10 only for Wi-Fi clients. Adapt other clients as their service operations become available.

**Already implemented.** [Panel app state](../panel/src/app/), [LCD UI](../panel/src/ui/), [web API](../panel/src/web/) and [web frontend](../panel/web/) share existing service calls. The panel persists [sensor requests](../ARCHITECTURE.md#sensor-requests) in `display.json`. [Snapshot handling](../panel/src/app/station.rs), [archive queries](../panel/src/app/history.rs) and the [history loader](../panel/src/app/history_loader.rs) work on `App` and are tested without a renderer.

PM2.5 start, CO₂ calibration and TVOC reset are each one operation in the [preferences](../panel/src/app/preferences.rs) and the shared [PM2.5 profile](../core/air-offsets/src/profile/pm25.rs). The LCD, web editor, backup restore and settings reset use them instead of changing the run counters. Only PM2.5 has a web action. The other two need the LCD dialog.

The LCD, web and driver share the rules for [Wi-Fi names and passwords](../services/air-wifi/src/contract.rs), and both clients share the manual clock correction and `Preferences::valid`. [Parity tests](../panel/src/web/tests/parity.rs) send the same input to both. Web edits add their own check that the page is current and that no editor is open on the LCD.

The [file check](../panel/src/services/update.rs) and the [installation worker](../panel/src/services/installation.rs) run programs from Services, on their own threads. `App` keeps the pages and the confirmation. Settings reset stays in `App` because it replaces its state together with the files.

A new action offered by both clients needs one operation and a parity test.

**Verification.** Run affected `air-display` tests with `cargo test --locked --offline -p air-display --lib app` or `cargo test --locked --offline -p air-display --lib web`, plus `make web-check` or `make preview-check` for the changed client. For sensor requests run `cargo test --locked --offline -p air-service --lib FILTER` with the matching filter below. Recheck counters after reset, restore and panel trials.

| Request | Filter | Required behavior |
| --- | --- | --- |
| PM2.5 off/on | `live::particles` | A new `pm25_run` discards the previous frame even when both changes happen between polls. |
| CO₂ calibration | `live::calibration` | Never replay a `co2_calibration_run` with `co2_calibrate` already set at startup. |
| TVOC reset | `live::voc` | Compare `tvoc_reset_run` with the last accepted run in the archive. A restart preserves a pending reset and cannot repeat an accepted one. |

**Acceptance.** Each migrated request satisfies its restart rule. Equivalent LCD and web operations return compatible results and errors. A slow operation cannot delay navigation or rendering. Device access and confirmation remain enforced by the operation owner.

### ARCH-16 [x] Define and enforce the extension host capabilities

**Prerequisites.** ARCH-07 and ARCH-09.

**Already implemented.**

- [API 1](../EXTENSIONS.md#contribution-points) provides declarative screens, settings and tiles. Its [parser](../extensions/air-package/src/manifest.rs) rejects `requires` and `permissions`, and reports only the version for a package of another API.
- The [API 2 contract](../extensions/air-package/src/api2.rs) is a separate manifest parser with [fixtures](../extensions/air-package/fixtures/api2/). It keeps the features of the host apart from the access an add-on asks for and the access the owner grants. It needs no interpreter.
- `Instance::check` decides on a whole batch of requests: allowed, undeclared, denied, stale or canceled. The host keeps this state, so a worker cannot widen its own access. Requests carry sensors and periods, never credentials or paths.
- The panel, the simulator and the [SDK](../sdk/) load API 1 packages through one function and report the same problems. The SDK runs API 2 through [air-lua](../extensions/air-lua/). The simulator runs it in a separate process behind [air-worker](../extensions/air-worker/), which checks every answer again. The panel refuses it.

Execution belongs to ARCH-17. A new request type must be added to this check together with its tests.

**Verification.** `cargo test --locked --offline -p air-package`, `cargo test --locked --offline -p air-addon-ui`, `cargo test --locked --offline -p lair`, and the panel package-loader and add-on preview tests.

**Acceptance.** Rooms still installs and renders. API 1 rejects both new fields. Unsupported versions and unknown required capabilities fail before activation. API 2 fixtures cover allowed, undeclared, denied, stale and canceled requests. SDK and host agree on validation errors.

### ARCH-17 [ ] Evaluate executable extensions as an optional product feature

**Prerequisites.** A Mac prototype can start independently with isolated fixtures. Device execution requires ARCH-16 and the isolation, recovery and measurement checks below.

**Already implemented.** The [desktop preview](../panel/tools/desktop/) runs [Lua add-ons](LUA-CANVAS.md#implementation-plan) with inline Canvas, limits on instructions, memory and drawing commands, and errors with source lines. The interpreter shares its process. Offline disable, trial and rollback for add-ons are proposed features.

**Remaining work**

- Measure memory and runtime cost before deciding whether to pursue a worker process on CGS1.
- Define and verify the actual process restriction mechanism on the target Linux system, including access to inherited descriptors, credentials, the filesystem and network. Establish bounds on execution time, memory, queues and drawing operations.
- Implement offline disable and recovery of the previous add-on revision and its compatible settings after an interrupted trial. Test an infinite loop, worker death and malformed output. Keep device execution disabled until the safety checks pass.

**Verification.** Execute the extension-specific plan's preview, resource, timeout, permission, and recovery suites. Check ARM builds and representative device measurements before shipping executable add-ons.

**Acceptance.** API 1 stays usable. Before enabling API 2 on devices, demonstrate enforced limits and isolation, offline disable, interrupted trial rollback with settings, responsive stock navigation and uninterrupted polling and history on a test CGS1. Record the measured memory and frame-time costs. A Mac demo alone leaves device execution disabled.

## Phase 5 — Simulator and systemic regression tests

### ARCH-18 [x] Reuse production contracts in simulated scenarios

**Prerequisites.** An existing contract and a reproducible scenario.

**Already implemented.**

- [System scenarios](../station/docs/SIMULATION.md#system-scenarios) list the test for each event, from cold boot to shutdown, for the virtual sensors and for the device rules with controlled inputs.
- The simulated and device packets are compared on the same readings in [state_contract](../station/tests/state_contract.rs). Both use the shared expiry and status rules from `air-sensors`.
- The simulator answers HTTP 404 for display history and calendar parameters and does not advertise them. The device routes are tested for the same forms.

Add a row to the table when a new boundary or regression needs a scenario. Radio, UART timing, power pins and battery behavior still need a CGS1.

**Verification.** Select the appropriate `cargo test --locked --offline -p air-service` target. Use `--test simulation` for scenarios, `--test simulation_reset` for simulated CO₂ and TVOC dialogs, `--test state_contract` for packets, `--test service` for simulated HTTP and `--bin air-service server::physical` for device routes. Use `make preview-check`, `make stand-check` or `make stand-runners` when the affected behavior needs that environment.

**Acceptance.** The same expected outcomes can be checked against the real contract and virtual counterpart. Intentional simulation differences are documented. Hardware-specific behavior has an ARM or physical-device acceptance case in the relevant component documentation. New system scenarios identify their fixture, commands and verifiable output.

### ARCH-19 [ ] Validate the completed system boundaries

**Prerequisites.** The changed operation and its ARCH-18 scenarios. Validate one boundary at a time. Include executable extensions only when shipping that feature.

**Already implemented.** [Workspace checks](../tools/check.sh), ARM checks, the virtual stand and [packaging targets](../tools/installer.mk) are available for combined validation.

**Verified without a device.** Compared with the commit that introduced this plan:

| Check | Before | After |
| --- | --- | --- |
| `air-display` firmware size, bytes | 7,659,324 | 7,711,996 |
| `air-service` firmware size, bytes | 2,498,780 | 2,628,404 |
| Peak memory in `make stand-check`, two runs, MB | 57.7 and 62.9 | 58.3 and 58.4, then 61.5 and 58.9 with the Wi-Fi service |

The host and ARM suites, `make stand-check`, `make stand-runners` and `make installer` pass on the combined changes. `make stand-runners` includes the Wi-Fi driver and its service in the supervisor, with a simulated radio. The Wi-Fi service accounts for most of the growth of `air-service`. The workspace and its tests compile from the source archive. Tests that read `station/scripts/dev` fail there, because the archive leaves the development scripts out.

**Verified on a CGS1.** The migrated panel ran from RAM with [`appliance-panel dev`](../station/docs/APPLIANCE.md#trial-display-update-without-stopping-sensors) next to the supervisor and collector installed before the Wi-Fi service. Each interval lasted about 100 s with untouched controls, Wi-Fi connected, MQTT and PM2.5 off:

| Mode | Panel | Panel CPU, % of one core | Panel PSS at the start, KiB | Mali memory at the start, KiB | Sum, KiB | Frames per second | Seconds per sensor cycle |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Sensors page | Installed | 9.34 | 28,296 | 6,148 | 34,444 | 0.7 | 2.02 |
| Sensors page | Migrated | 9.31 | 31,772 | 2,860 | 34,632 | 0.5 | 2.01 |
| Screensaver | Installed | 26.16 | 30,356 | 8,196 | 38,552 | 27.2 | 1.98 |
| Screensaver | Migrated | 26.40 | 33,828 | 4,908 | 38,736 | 27.1 | 2.01 |

The memory use did not grow: the sums differ by less than 0.2 MB. PSS alone is 3.4 MB higher, but the Mali driver holds that much less, and its mappings count as zero in `/proc/PID/smaps`. Compare the sum of both figures. The font atlas grows from 2048×256 to 2048×512 once more glyphs have been shown, which adds 2 MB to each figure. This happened during the interval of the migrated panel on the sensors page, so its PSS was 33,824 KiB at the end. In the Mac preview the live allocations of both versions differ by 4 KB.

The collector kept its process through both switches and the return to the installed panel, and the settings file did not change.

The complete pair was then installed as a signed update. The boot manager confirmed it within a minute of the restart, the Wi-Fi link returned without help, and every earlier reading stayed in the history. Shortly after that start, the supervisor used 0.82 % of one core and 807 KiB PSS, and the collector 2.12 % and 1380 KiB. Before the update they used about 0.83 % and 374 KiB, and 2.0 % and 1,626 KiB.

Over the next 16 minutes the pair wrote 68 KiB to `/data` in 28 operations, with one quarter-hour saved to the history and the debug log on. At this rate it would write about 6 MB a day. Repeat it by comparing the `rknand_data` line of `/proc/diskstats` before and after the interval: the counters include the file system journal. The supervisor used 0.85 % of one core, the collector 2.05 %, and the memory of both stayed the same. There is no such figure for the pair installed before.

With the display off on the menu page, 100 s used 8.71 % of one core for the panel, 1.96 % for the collector and 0.81 % for the supervisor. The [December 16 panel](../panel/docs/COMPARE.md#installed-74dedf0a-panel-december-16) used 8.35 %, 1.44 % and 0.89 % on the same page. The collector used 2.0 % before the migrated update, so its increase is older. The three processes use 38,589 KiB PSS, as against 38,268 KiB. The driver holds another 8,088 KiB, where the earlier measurement showed none.

**Remaining work**

- Follow the matching product-roadmap acceptance steps on the device for the migrated update, backup, restart and Wi-Fi operations.
- Repeat the installer and source packaging checks before a release. They pass after the crate moves in ARCH-20, including a build from the archive in a path with spaces.

**Verification.** Run `make check-all` and relevant virtual scenarios at the combined boundary. For packaging changes or release validation run `make installer` (includes `make firmware`) and the applicable source/package checks in [RELEASE.md](RELEASE.md).

**Acceptance.** Measured resource use remains suitable for the CGS1. Full verification results identify both covered behavior and pending hardware acceptance. A migrated boundary is ready for directory reorganization after its compatibility and regression checks pass.

## Phase 6 — Repository organization

### ARCH-20 [ ] Group stabilized modules into the six architectural areas

**Prerequisites.** ARCH-19 for the modules crossing a physical directory boundary. Move one verified responsibility group per task. Independent groups can stay in place.

**Already implemented.** [Cargo.toml](../Cargo.toml) defines a single workspace with a shared lockfile and target cache. The existing firmware entry points are `air-service` and `air-display`.

| Group | Moved | Still elsewhere |
| --- | --- | --- |
| Core | [air-sensors](../core/air-sensors/), [air-offsets](../core/air-offsets/) in [core](../core/) | Sensor processing and history in [station](../station/src/) |
| Platform | [device-paths](../platform/device-paths/), [device-assets](../platform/device-assets/) in [platform](../platform/) | Sensor protocols and hardware detection in [station](../station/src/), [panel device integration](../panel/src/device/) |
| Services | [air-wifi](../services/air-wifi/), [mqtt-profile](../services/mqtt-profile/) in [services](../services/) | Supervisor and MQTT in [station](../station/src/), [panel services](../panel/src/services/) |
| Interface | [air-ui](../interface/air-ui/) in [interface](../interface/) | [Panel](../panel/) |
| Extensions | [air-package](../extensions/air-package/), [air-addon-ui](../extensions/air-addon-ui/), [air-worker](../extensions/air-worker/), [air-lua](../extensions/air-lua/) in [extensions](../extensions/) | [SDK](../sdk/), which authors use by this path |

Package names did not change. The temporary files, the journal and the forecast model serve several groups and stay in [crates](../crates/).

**Remaining work**

- Use the six logical groups in [ARCHITECTURE.md](../ARCHITECTURE.md) as the target map. Begin with existing modules and crates whose ownership is now clear. Retain package names and the two firmware entry points through the move. Decide the crate boundaries based on actual compile-time dependencies, reuse, and target requirements.
- Before moving files, locate their references in `Cargo.toml`, `.cargo/config.toml`, `Makefile`, `xtask`, shell scripts, `.github/workflows/`, source exports, examples, tests, generated web assets and documentation. Include `include_str!`, `include_bytes!`, `env!("CARGO_MANIFEST_DIR")`, and runtime asset paths in the review.
- Update members, inherited profiles, paths and source-package allowlists as a coordinated change. Preserve the single root Cargo lockfile and target cache. Validate paths for both repository and standalone source builds, including paths with spaces.
- Link development documentation to the new locations. Update user-facing bilingual pages together when a referenced path or command changes. Keep [PLAN.md](../PLAN.md) focused on product and release work.

**Verification.** Check Cargo metadata for each moved member, then run that package's check and tests. Run `make check-all` at the final group boundary. If packaging paths change, run `make source` and `make installer` (includes firmware). Extract the source archive into a temporary directory with spaces in its path and verify Cargo metadata and the standalone build entry point.

**Acceptance.** The physical layout expresses the agreed ownership, the package and executable identities and deployment paths remain compatible, and the normal build, test, preview, installer and release entry points work. The repository has a single source of truth for each architectural concern and a maintainable workspace for future agents.

## Final review

- [ ] Each architectural group has a clear responsibility and dependency direction.
- [ ] Device-specific code lives behind the appropriate Platform or service boundary.
- [ ] Each shared system resource has a documented owner and an exercised recovery contract.
- [ ] The LCD, web, SDK and simulator use defined operations and compatible data contracts.
- [ ] API 1 validation and compatibility hold. If executable add-ons are enabled, verify permissions, resource limits, isolation, offline disable and recovery on the target.
- [ ] Host, ARM and relevant virtual and physical-device acceptance results are recorded.
- [ ] Build and installer entry points, public API formats, history, signed updates and rollback are compatible with the supported deployment model.
