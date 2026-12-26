# CGS1 standalone mode

Working configuration for the first-generation CGS1 on firmware 4.1.8_0287. After Linux boots, the Rust collector, its supervisor, and the egui display run. They do not need a Mac. There is no session time limit. On a normal start, SnowApp, its watchdog, and MiIO do not launch. The original programs are kept for emergency rollback. The kernel, bootloader, and partitions are not changed.

## Panel development over USB

From the `Qingping CGS1` directory, run **`make panel`**. The command builds the ARM version of `air-display` with the web interface, checks the connected device, and replaces the panel until the next reboot. The display opens on the home page, and any unsaved input and the web server session end. If this build is already running, the display stays as is.

**`make panel-base`** restores the installed egui. **`make status`** shows the status without making changes. The collector, logging of readings, and autostart keep running. Testing a local build does not require waiting for a quarter-hour boundary.

With `next=promotion`, the `next-panel` and `next-station` lines show the versions assigned to the next boot. The `air-display` and `air-service` fields identify the running builds. `slot` is `base` for the main panel, `trial` for a test run from flash and `ram` for a panel started by `make panel`. Before replacing the panel in RAM, the manifest of the staged update, the files, and the boot script are checked. If the checks do not match, the replacement is canceled. Running in RAM keeps the next-version assignment.

[The code](../../tools/appliance/src/panel.rs) creates a temporary RAM filesystem with a 24 MiB limit in the empty `appliance/panels` directory. Existing files on flash or a foreign mount point block the switch. Before copying, free memory for the file plus another 24 MiB is required. After SHA-256 verification, launch of the new panel, counter growth, and process reconciliation, only the previous test panel in RAM is deleted. The temporary files disappear after a reboot.

### Checking a running device

In the `Qingping CGS1` directory, run **`make verify`**. Over USB, the command checks the processes and checksums and compares the panel and collector counters over seven seconds. Then the [history check](../../tools/telemetry/src/history.rs) reconciles a temporary SQLite copy on the Mac with the API responses for 24 hours and 30 days. It checks the RK816 clock against Linux and the presence of the latest quarter by device time. All timestamps in the report with the `Z` suffix are in UTC. Accuracy against an external reference and timekeeping without power require separate checks.

During the first six seconds of a quarter, the previous point is acceptable. If the device started after a missed write, repeat the check after the next quarter. If the file changes during copying, rerun the command. The check does not restart programs, change settings, or schedule an update.

### Development log

Keep **`make logs`** open in a Mac terminal from the `Qingping CGS1` directory. You can run `make panel` in another terminal. The command shows changes and immediately saves each line to a new private `station/recordings/logs/qingping-*.log`. Press Ctrl+C to stop recording. For a one-off check without creating a file, use **`make logs ONCE=1`**.

The [monitor](../../tools/telemetry/src/logs.rs) checks the active panel, sensor status, Wi-Fi, MQTT, and the clock over USB every two seconds. If the polling counter or panel reports stop for 12 seconds, `stalled` appears, and when they resume, `resumed`. After a connection drop, the monitor reconnects. Raw API responses, passwords, client addresses, and tokens are not copied to the log.

The [test panel](../../panel/src/device/panel/trace.rs) keeps the last 24 display changes in `panel.events` in a private session directory on tmpfs: page, display mode, sensor, chart period, save error, and web access status. If the connection was down longer than the buffer could cover, `missed` is printed. The main panel only provides a `panel.health` snapshot every five seconds.

### Persistent storage

**`make metrics`** reads over USB once a minute the Linux uptime, MemFree, the ext4 per-session write counter, and three Rockchip erase counters. The private log stays on the Mac in `station/recordings/metrics/`. **`make metrics ONCE=1`** prints a single line without a file.

| Data | Where and how long it is stored |
|---|---|
| LCD changes in the test panel | The last 24 events in device RAM, with no flush to NAND |
| Detailed event log and metrics | Files on the Mac while `make logs` and `make metrics` are running |
| Polling every 2 s | [Current sample](../src/live/feed.rs) in RAM. The [archive](../src/history/archive.rs) saves one qualifying sample per quarter hour along with the thermal correction |
| Recovery state | Snapshots at startup and normal shutdown, on loss of trusted time, and the TVOC baseline roughly once an hour. Profiles are saved on change |

The CGS1 has 256 MiB of NAND, and the `/data` partition (ext4 on `/dev/rknand_data`) occupies 112 MiB. `/tmp` is tmpfs. The counters can be reread without writing to the device. The `*_EC` fields are hexadecimal. The ext4 counter shows the write volume for the session, not the remaining cell endurance.

```sh
adb -d shell 'grep -E "Device Capacity|^(min|avg|max)_EC|Err Cnt|Totle Write" /proc/rknand'
adb -d shell 'cat /sys/fs/ext4/rknand_data/session_write_kbytes; df -k /data'
```

## Current status and rollback

For a factory CGS1, use [USB installation and rollback](../../INSTALL.md): `./local-air status` and `./local-air rollback` with its verified backup. The development commands below expect the older dashboard startup hash.

Run them from `station` with USB connected. The first two commands only need ADB and Rust with Cargo.

| Command | Result |
| --- | --- |
| `sh ../tools/run.sh appliance status` | Shows the next-boot selection, the saved mode, and the latest process timestamp |
| `sh ../tools/run.sh appliance verify` | Checks the running pair twice with a 7 s pause: PID and parent, access to ttyS0 and input, active DRM, the SQLite integrity log, current data, and two history windows. Reports sensor, Wi-Fi, and MQTT status |
| `sh ../tools/run.sh appliance restore` | **Exits standalone mode.** Removes the persistent launch, atomically restores the stock file, and hands control back to SnowApp with its stock network services. Does not delete history |

To [compare load](../../panel/docs/COMPARE.md#load-with-the-display-off), run `sh ../tools/run.sh measure-appliance --seconds 32`. In the report, 100% CPU corresponds to one core.

In steady state, `next=appliance`, `keep=yes`, and `session=ready` are expected. Between the start of boot and the readiness confirmation, the next boot is temporarily stock, so `next=stock` with `session=starting` right after boot is normal. The installed bundle is in `/data/.local-air/appliance`. Do not replace running files or delete this directory.

## Updating the collector and panel together

The [update tool](../../tools/appliance/src/upgrade.rs) uses the `pair-b` directory. [Version profiles](../../tools/appliance/pins.txt) link the verified manifest and startup script hashes to the update directories. Writing to an occupied directory is blocked, and old versions are not deleted automatically.

```sh
sh ../tools/run.sh appliance status
sh ../tools/run.sh appliance verify
sh ../tools/run.sh appliance-upgrade status
```

The usual sequence is `check`, `stage`, the [`appliance-history --before` snapshot](STATION.md#history-preservation-during-updates), `arm`, and a reboot with `sync && /sbin/reboot` (`adb reboot` hangs on this device). After about 25 cycles, expect `slot=base`, `keep=yes`, `session=ready` and the same pair for the next boot. After the next quarter-hour write, run `make verify` and `appliance-history --after`. Then pin the new base in pins.txt with `appliance-upgrade pins`.

- `check` checks the original version, power, and space, including a reserve. If space is short, copy `pair-b/previous` to the Mac, verify it, and remove it with `prune`.
- `stage` receives the bundle in `/tmp`, verifies it, copies it to `/data` and publishes it with a single rename. If USB disconnects after copying, `pair-b.incoming` remains: `status` shows it, and `cleanup` removes it.
- `arm` assigns the pair to the next boot. Before the reboot, `cancel` withdraws it. `cleanup` and `prune` do not remove a staged but unassigned pair.
- On boot, the [one-time script](../scripts/appliance/appliance-upgrade.sh.in) restores the stock startup script, checks both bundles, and keeps the previous pair in `pair-b/previous`. The new pair contains `keep` and pins its launch after 20 confirmed polls. On failure, the device falls back to SnowApp.

The [switch test](../../tools/appliance/src/tests/boot.rs) checks that on launch, failure, and rollback, `history.sqlite3`, `display.json`, and `mqtt.json` keep their contents and inode numbers, in both `/bin/sh` and `dash`. The [transfer check](../../tools/appliance/src/tests/staging.rs) covers a changed build, an interrupted transfer, file corruption, assignment, and cancellation.

`mqtt.json` stays next to the history. The installer verifies its type, permissions, owner, size, and inode and uses `/health` to check that the collector accepted the profile. The password is not sent to the Mac.

### Checking a pair without the device

Run `make firmware` at the project root. From `station`, `build` and `inspect` work on the Mac without ADB. A new snapshot needs a free path, and `--station` and `--display` are given together.

```sh
old=recordings/paired-AK1EgZ/bundle
dir=$(mktemp -d "$PWD/target/recovery-pair.XXXXXX")
sh ../tools/run.sh appliance-upgrade build --bundle "$dir/bundle" --original "$old/original" \
  --station ../target/armv7-unknown-linux-musleabihf/firmware/air-service \
  --display ../target/armv7-unknown-linux-gnueabihf/firmware/air-display
sh ../tools/run.sh appliance-upgrade inspect --bundle "$dir/bundle"
```

Only bundles built with the current startup scripts and program names pass inspection. Build both programs with installer settings: fat LTO, `codegen-units=1`, the `firmware` profile. The collector build is reproducible byte for byte.

### Restoring a pinned pair after a fallback

If supervision returned the device to SnowApp (for example, after a collector stop), the pair files and history stay in place:

1. Check the hashes of `original`, `manifest`, and `launcher` against [pins.txt](../../tools/appliance/pins.txt), verify `sha256sum -c manifest` and the original `start.sh`, then assign `launcher` for a single boot with `ln` and `mv`.
2. Reboot with `sync && /sbin/reboot` and wait for `session=ready`.
3. Run `appliance keep`. It checks the manifest and `launcher` on the device against the `current` line in pins.txt and pins the `launcher` already there.

After `sync && /sbin/reboot`, ext4 on `/data` replays its journal as after a power loss. Only shutdown from the display closes it cleanly. Pass short scripts as an `adb shell` argument: `adb push` to `/tmp` is unreliable on this Mac.

### Repeating the first installation after a USB disconnect

On a repeated `install`, the [installer](../../tools/appliance/src/usb.rs) checks that the files on the device belong to this build and calls `--setup-station` even if the SQLite file exists. The [collector](../src/live/station.rs) finishes creating the schema and importing missing parameters, writes the board profile last, and checks database integrity. An unknown profile or readings without a profile stop the installation. The database path must not be a link. The [USB tests](../../tools/appliance/src/tests/staging.rs) cover both interrupted states: an empty file and a schema without a profile.

### Process check at startup

In the factory copy, `data/bin/miio/miio.sh` starts the client and a helper, `miio_client_helper_nomqtt.sh`, which can outlive the client. Before starting the pair, the [supervisor script](../scripts/appliance/appliance-guard.sh) checks both processes, the truncated name `miio_client_hel`, and the MiIO exchange utilities, and returns code 4 on a conflict. On the CGS1, `pidof` does not find these scripts because both run as `sh`, so the [collector](../src/supervisor/appliance/mod.rs) also checks `/proc` before starting worker processes and before Wi-Fi changes. It shares a [name list and path parsing](../../platform/device-paths/src/vendor.rs) with the panel. A mention of the file in another command's arguments does not block startup. The checks do not stop other processes and do not prove the absence of network requests: that requires a gateway log.

## Trial display update without stopping sensors

Replacing the active binary or stopping the panel with a signal can trigger an emergency fallback. Use these commands from `station` with USB connected.

| Command | Action |
| --- | --- |
| `sh ../tools/run.sh appliance-panel check` | Checks running processes and the local ARM build. Prints the active version ID and the file hash for the trial |
| `sh ../tools/run.sh appliance-panel try` | Transfers the new build, verifies SHA-256, asks the supervisor to switch only the display, and checks that cycles advance and the collector PID is unchanged |
| `sh ../tools/run.sh appliance-panel base` | Restores the original egui from the installed bundle without starting SnowApp |

On an [OTA-enabled installation](../../docs/OTA.md), use `appliance-panel dev`, which keeps the trial panel in RAM. It requires the OTA dispatcher at the next boot, the committed pair in place and no pending update.

For `check`, `try` and `dev`, you can specify `--display PATH`. Switching the display closes the current interface, and unsaved changes are lost. Each new file takes space in `/data/.local-air/appliance/panels/<sha256>/air-display`, and the script keeps at least 12 MiB free. The selection lasts until reboot and does not change start.sh, the manifest, or the base build.

The supervisor accepts the request from the session's private directory and checks the owner, permissions, absence of links, and the hash. The old panel must exit before a new DRM session opens. `panel.version` confirmation appears after two increasing cycle numbers from the panel. If the trial version fails to start, hangs, or crashes, the supervisor starts the base egui. If the base version fails again, the stock emergency fallback applies. Tests: `sh ../tools/run.sh test appliance staging` and `cargo test --release --locked --offline supervisor::appliance`.

## Promoting the trial panel to primary

The [script](../../tools/appliance/src/promote.rs) checks the current base against the `current` line in [pins.txt](../../tools/appliance/pins.txt) and requires the selected panel to already be running in the trial slot. None of the commands reboot the device. For `check`, `stage`, and `arm`, you can specify `--display PATH_TO_PANEL`.

| Command | Result |
| --- | --- |
| `sh ../tools/run.sh appliance-promote status` | Shows the next-boot script, whether prepared files exist, and the base version hashes |
| `sh ../tools/run.sh appliance-promote check` | Verifies the process version on the LCD, the local ARM build hash, collector operation, the original bundle, and available space |
| `sh ../tools/run.sh appliance-promote stage` | Creates `/data/.local-air/panel-b`. Requires an ARM build of the `appliance-space` example. Boot remains unchanged |
| `sh ../tools/run.sh appliance-promote arm` | Schedules the switch for the next boot. For `try`, cancel the scheduling first |
| `sh ../tools/run.sh appliance-promote cancel` | Restores the previous boot script before a reboot and keeps the prepared files. Also works with the collector stopped |
| `sh ../tools/run.sh appliance-upgrade cancel` | Same for a scheduled pair |
| `sh ../tools/run.sh appliance-upgrade cleanup` | Deletes copies left after a USB disconnect: `*.incoming`, `*.XXXXXX`, and their `.old`. Leaves and reports a directory with unrelated files or a scheduled `switch` |
| `sh ../tools/run.sh appliance-upgrade prune` | Deletes upgrade directories that only have `previous` left after a successful switch. Requires the boot to point to the verified base. Save a copy on the Mac beforehand |
| `sh ../tools/run.sh appliance-upgrade pins` | Verifies the booted base and prints new `pins.txt` lines if it is not there. Does not modify the file: review and commit the lines manually |
| `sh ../tools/run.sh appliance-upgrade recover` | If power was lost between the two renames of a switch, restores the verified `previous` in place of the base. Autostart is then enabled separately |

The panel and the collector read the same `mqtt.json`. Its schema number is embedded in both programs as `LOCAL_AIR_MQTT_PROFILE_SCHEMA_N`, and builds without the marker use schema 1. `appliance-panel` and `appliance-upgrade` refuse to proceed if the panel's number differs from the installed collector. The number is incremented only if the previous program cannot read the saved profile.

To replace an already armed bundle before rebooting, run `check-refresh --display NEW --previous COPY` and then `refresh` with the same arguments. NEW must match the panel running in RAM, and COPY the panel in the pending bundle. `refresh` reverts the launch to the base, verifies the new bundle, and only a separate `arm --display NEW` arms it.

During `stage`, the verified panel is copied to flash because the trial slot in RAM is lost on reboot. On the next boot, the script restores the stock startup file, verifies both bundles, and switches directories. The previous base stays in `panel-b/previous`. A crash between renames leaves the next boot on the stock path.

**Panels share a collector.** In a single-panel update, `next/air-service` is a hard link to the active collector. Overwriting it in place corrupts both versions. If only the new panel fails verification, the script tries the previous pair. If the shared collector is corrupted, or the supervisor ends the session after a repeated panel failure, the stock startup is used. The [switchover test](../../tools/appliance/src/tests/boot.rs) covers seven failure scenarios with a shared collector, including an interruption between renames.

After a successful boot, check `appliance-promote status`, `appliance-panel check`, and `appliance verify`. Expect `previous=retained`, the new panel's hash on the base file, active version `base`, and advancing cycles.

## How the protection works

1. S12 sources the [startup script](../scripts/appliance/appliance-start.sh.in). In a separate process, it restores a verified copy of the original start.sh before the devices are opened and checks the manifest. Other Linux services, including ADB, continue starting.
2. The [boot script](../scripts/appliance/appliance-guard.sh) sets the time from the RTC and waits for the board's device nodes. If the RTC fails, it passes `LOCAL_AIR_RTC_FAILED=1` for [running without a date](STATION.md#cold-start-without-a-date). It creates a private tmpfs directory for the session and launches `air-service --appliance`. The [parent](../src/supervisor/appliance/mod.rs) holds the supervisor lock. Before publishing `wifi.lock` or starting the collector, it checks for an [interrupted settings reset](../../panel/README.md#interrupted-settings-reset): the base display has 18 seconds to complete recovery, and a timeout or invalid record stops Local Air startup. The collector opens HTTP on 127.0.0.1:18787, the CO₂ port, and SQLite. The first completed cycle allows the panel to start.
3. The [panel](../../panel/src/device/station_panel.rs) checks the shared parent process, start time, launch arguments, and private directory. After the first frame, it checks the DRM buffer binding. Confirmations every 5 s are tied to the number of the last poll, even with the display off. The parent publishes to `pair.health` the collector's completed cycle (`cycle`) and the last poll accepted by the panel (`displayed`).
4. After each program's first confirmation, no progress for 12 s counts as a failure. If the panel stalls once, only egui is restarted. On a repeated panel failure within 120 s or loss of the collector, the supervisor ends the session. If the collector responds, it saves a checkpoint before exiting. The script waits for the devices to be released and launches the stock path. A kernel hang or simultaneous loss of all watchers is not covered.
5. To make the launch permanent, two consecutive reports with both numbers increasing and `displayed` at least 20 are required. The panel may lag the collector by up to six cycles. An early failure leaves SnowApp booting.
6. Shutdown via the button requires confirmation on the display, a one-time request, clean exit of both processes, and confirmation from the closed database. On external power, the stock charging mode is used.

### Supervisor loss test

`--station-panel` asks Linux for `SIGKILL` when the parent thread exits and then checks the parent via `/proc` to catch an earlier exit. If the supervisor is lost, the collector saves history the same way as before.

The [container test](../../panel/examples/guard_loss.rs) runs the real panel binary with a simulated supervisor and collector, stops the panel with `SIGSTOP`, terminates the supervisor, and checks that the panel exits with `SIGKILL`. Run it from `panel` with native Linux binaries. QEMU ARMv7 emulation on a Mac alters `/proc` and is not suitable.

```sh
cargo build --release --locked --offline --bin air-display --example guard_loss
out="$PWD/../target/release"
docker run --rm --network none --read-only --cap-drop ALL --security-opt no-new-privileges \
  --tmpfs /tmp:rw,noexec,nosuid,size=1m \
  -v "$out/examples/guard_loss:/data/.local-air/appliance/air-service:ro" \
  -v "$out/air-display:/data/.local-air/appliance/air-display:ro" \
  --entrypoint /data/.local-air/appliance/air-service busybox:1.37
```

The BusyBox container requires statically linked binaries. On Linux with glibc, use the musl target or an image with matching system libraries.

## Low-battery shutdown

The [power watcher](../src/supervisor/appliance/battery.rs) replicates SnowApp's threshold: `BatteryRunner::refreshBattery` compares the integer percentage with 9 (0x1d6044) and calls `shutdownDevice` (0x1d610c) once. Low-battery triggering has not yet been tested on the CGS1.

In permanent mode, the watcher reads `capacity`, `present`, and `status` while the sensor and display counters advance. It needs two samples between one and six seconds apart in which the battery is present, `Discharging`, and at 0 to 9%. At 10%, with power connected, on a read error, a panel change, or a long pause, the count restarts.

A trial boot does not enable this feature. It requires the session's ready marker, the `keep` file, and a confirmed link between `start.sh` and the next-boot script. With an armed update, the watcher also recognizes `switch` in the panel and pair [update directories](../../platform/device-paths/src/lib.rs) by device and inode number and checks that `next/launcher` and `next/keep` exist.

When discharge is confirmed, the request is created automatically with the same [one-time key](../src/supervisor/shutdown.rs) as manual shutdown. The collector stops PM2.5, saves history and the heating correction, checks SQLite integrity, and closes the database. History that cannot be saved [does not block the shutdown](STATION.md#graceful-shutdown-and-history-preservation). The [boot script](../scripts/appliance/appliance-guard.sh) checks the confirmation, flushes writes, and checks the power source again. If an adapter was connected in the meantime, the stock charging mode is selected. On a fallback request or unknown power state, no power command is issued.

Tests: `cargo test --release --locked --offline supervisor::` and `sh ../tools/run.sh test appliance guard`.

## What the test rig covers

`make stand-runners` runs the independent polling scenario with the device's CPU quota and all station and Wi-Fi driver tests under ARMv7 in Docker (QEMU `cortex-a7`, 4 cores, 220 MiB, no network).

| Item | Tests |
|---|---|
| Shutdown at 9 % charge | `only_a_present_discharging_battery_below_ten_qualifies`, `low_charge_uses_the_clean_pair_exit_even_with_a_queued_panel_change`, `deferred_update_hook_keeps_low_charge_shutdown`, `battery_request_requires_the_live_ticket_and_never_replaces_the_ui` |
| Panel failure and fallback to stock startup | `frozen_panel_is_replaced_without_restarting_station`, `two_crashes_hand_back_after_checkpoint`, `killed_worker_releases_confirmed_display_without_authorizing_shutdown` |
| Shutdown cycle | `shutdown_requires_both_clean_exits_and_a_matching_checkpoint_ticket`, `supervised_shutdown_flushes_deferred_quarter_and_latest_sample_before_done`, `history_that_cannot_be_saved_does_not_block_shutdown` |
| Network without WAN and DHCP option 42 | `only_the_verified_appliance_client_requests_option_42`, `cold_start_without_ap_and_dhcp_outage_eventually_recover`, `dhcp_without_dns_finishes_on_the_second_host_and_returns_to_first_next_hour`, `resolver_rewrite_cannot_mix_networks_or_require_dns_for_a_lan_server` |
| RTC failure and date persistence | `manual_recovery_wins_and_reports_rtc_failure_separately`, `stuck_initial_date_allows_manual_or_automatic_recovery`, `offline_reboot_and_pending_dhcp_preserve_all_96_quarters`, `prolonged_outage_requires_confirmed_date_before_expiry` |
| Sensor delays and hangs | `stand_independent_runners_delays_hangs_and_quarter_boundary` with the device's CPU quota |

The rig does not model hardware power, the bootloader, the RK816 RTC, or the sensors. Booting after connecting the charger, returning to SnowApp, the PM2.5 board register, physical S8 recovery, the TVOC baseline, and the K coefficient are verified only on the CGS1.

## Network and settings

The [network thread](../src/supervisor/wifi.rs) handles wpa_supplicant and DHCP. The device polls sensors without a network. On the first standalone boot, the saved profile in `/data/etc/wifi/wifi.conf` can carry the DISABLED flag. The [recovery script](../scripts/appliance/appliance-wifi.sh) enables only an unambiguously matching disabled profile, once, in memory. It does not switch the active network or use SAVE_CONFIG. Networks can be [changed from the display](NETWORK.md#changing-the-network-from-the-display).

Publishing via [local MQTT](NETWORK.md) is optional. Time, backlight, language, and PM2.5 enablement are stored in `/data/.local-air/display.json`.

"Settings → Sensors → PM2.5 sensor" controls measurements without restarting the service. The collector checks the board, port access, and whether power can be safely removed, publishes `pm25.ready`, and opens ttyS2 after the user enables the sensor. While the sensor is active, supervision needs the `pm25.dirty` file for crash recovery. Do not delete it manually. If startup fails, the next attempt happens after the switch is turned off and on again.

### PM2.5 restart

The LCD, web editor, backup restore, and settings reset use the [shared PM2.5 settings](../../core/offsets/src/profile/pm25.rs). Enabling a previously disabled sensor increments `pm25_run` in the same file as `pm25_enabled`. An old profile without a run number is read as run 0. Other settings do not restart the sensor. A UI reset restores the factory state with PM2.5 enabled.

The [collector](../src/live/particles.rs) checks the number after reading the UART. If the owner turned the sensor off and on between two polls, the previous frame is discarded. In `/v1/state`, the number is `sensors.pm25.pm25_run`. While the response belongs to an old run, the panel does not show its value.

[History](../src/history/archive.rs) stores all channels from a single cycle. If the last poll before a quarter-hour boundary recorded the shutdown, the PM2.5 chart leaves a gap. If the shutdown was first detected after the boundary, the last valid point before it may be archived.

### PM2.5 night mode

On "Settings → Sensors → PM2.5 sensor", the "Measure at night" switch and the "Interval" row control the fan at night: "Continuous", or every 15, 30, or 60 minutes. The night rows are shown only while the sensor is enabled. Turning the switch off writes `paused` and keeps the previous interval in `pm25_night_last`. Night is the same `from`–`to` window as the display night shutoff, in the `clock.offset_min` time zone, even if the display shutoff is disabled. With "Same time as display" off, `pm25_own_night: true` and a separate `pm25_from`–`pm25_to` window apply, 23:00–07:00 by default. The choice is stored in `pm25_night`:

| Value | At night |
| --- | --- |
| `continuous` | The sensor runs all the time. An unknown value is read the same way. |
| `quarterly` | The sensor turns on 75 s before the interval boundary and off 15 s after it, 90 s per interval. `pm25_night_minutes` is 15, 30, or 60, any other value is read as 15. At 30 and 60, history has gaps between points. |
| `paused` | The sensor is off until the end of the window. History has a gap at night. |

The shared schedule decides whether a session is needed now. The [collector](../src/live/particles.rs) controls the hardware session. Each night shutdown is a full session: the `pm25.dirty` marker, power removal and reset, multiplexer restore, and marker removal, so supervisor recovery applies after any failure. Until the clock is trusted, the sensor runs continuously. A startup error stops attempts until the switch is toggled, so a faulty port is not powered on every 15 minutes.

During a pause, `/v1/state` returns PM2.5 with `disabled` status, the previous `pm25_run`, and `pm25_paused: true`, and `/v1/settings` still reports `pm25_enabled: true`. The panel shows "Night pause". Run `cargo test --offline --locked --lib particles` in `station` and `cargo test --offline --locked --lib pm25` in `panel` to check the schedule, run IDs and v1 profile compatibility.

### CO2 calibration and ABC

"Settings → Sensors → Sensor calibration → CO₂" replaces the stock CO₂ reset. Both sensors use the same confirmation, cancellation and fresh-air checks.

**Sensirion SCD30** (experimental) requires both calibration attributes on the factory driver. At 240 s, the collector checks that the current reference is readable, writes 405 ppm via `scd30_set_recalibration` and checks `scd30_read_recalibration`, with up to two retries on a mismatch. An I/O error stops the operation. After another 60 s the reference is checked again. Automatic self-calibration is unchanged.

**Senseair S8** uses Modbus. Per [TDE2067](https://senseair.jp/wp-content/uploads/2020/06/Modbus-on-S8-TDE2067.pdf), HR1 (acknowledgments), HR2 (commands), and HR32 (ABC period in hours, 0 means off) are used. The stock `CO2S8::restore` sends the same [frames](../src/sensors/s8.rs).

Manual S8 calibration sets the current reading to 400 ppm. After confirmation, the panel increments `co2_calibration_run` and sets `co2_calibrate: true` in `display.json`. The [service](../src/live/calibration.rs) waits 240 s, like the stock firmware, and the owner can cancel. It then requires the last reading to be no older than 10 s and no higher than 1000 ppm, clears HR1, writes `0x7C06` to HR2, and after 6 s checks bit 5 in HR1. A request found in the profile at startup is not executed again.

The S8 ABC switch writes `co2_abc`. The collector reads HR32 once at startup and writes 0 or 180 h only on a mismatch, because HR32 is stored in EEPROM. Without `co2_abc`, the sensor keeps its own setting.

Progress is published in `/v1/state` as `co2_service`: `phase` (`idle`, `waiting`, `applying`, `finished`, `failed`), `run`, `reference_ppm`, `duration_ms`, `remaining_ms`, `error`, and `abc_hours`. Calibration writes happen only in standalone mode and have not yet been tested on the device.

### TVOC reset

"Settings → Sensors → Sensor calibration → tVOC" replicates the stock `TVOCRunner::restoreSensor` ([analysis](LIFECYCLE.md#channel-preparation)). After confirmation, the panel increments `tvoc_reset_run`. The [collector](../src/live/voc.rs) compares it with the last accepted number in the archive. For a new number, it deletes the saved baseline, records the number, and starts a 14,400 s initialization. After 900 s it repeats `iaq_init`. When the countdown ends, it reads and saves the new baseline from `iaq_baseline`, retrying in an hour on failure.

A profile without the field is read as 0. The first number after installation and a number lower than the accepted one are only recorded. A collector restart neither repeats nor loses a reset. The accepted number is published as `tvoc_reset_run`. While the panel number is higher, the button shows "Initializing sensor". The reset runs only in standalone mode and has not yet been tested on the device.

## Build and first installation

Follow [the USB installation guide](../../INSTALL.md) for a stock device. It covers the browser wizard, building the CLI with `make installer`, a one-boot trial, confirmation and rollback.

## Verified on the device

- Persistent startup from flash on an installed CGS1, including after a reboot, a normal shutdown from the display and a hard power loss: the pair starts without SnowApp, watchdog, or MiIO, reaches `session=ready`, and all saved quarter-hours and profiles survive. After a power loss, ext4 replays its journal. RK816 keeps the date.
- Pair and panel updates through `pair-b` and `panel-b`, panel replacement in RAM without restarting the collector, and restoring a pinned pair after a fallback to SnowApp.
- Two days of operation without a missing quarter-hour, including an update and a restart. Every reading was taken within two seconds of its quarter-hour boundary, and the RTC matches the system clock. To repeat, copy `history.sqlite3` over ADB and look for gaps longer than 15 minutes in `quarters`.
- Wi-Fi recovery on DHCP, MQTT, PM2.5 night mode, and the first S8 HR32 read.

Still unverified: first installation and rollback on an untouched CGS1, low-battery shutdown, CO₂ calibration and TVOC reset writes, recovery from a hang on a real LCD, memory after a long run, and traffic monitoring at the gateway.
