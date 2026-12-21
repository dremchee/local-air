# Reconciling readings on the CGS1

On firmware 4.1.8_0287, `--observe` mode processes the data the stock app receives from the physical sensors. Polling, power, TVOC warm-up, and UART ownership stay with SnowApp. For long recordings, use [direct polling mode](RECORDING.md). The one-off S8 request is tested [separately](#direct-s8-check-and-automatic-rollback).

## Recording over USB

From the `station` directory on a Mac with the CGS1 connected and ADB access to the device's processes, run

```sh
sh scripts/arm-cargo.sh build --offline --locked --release
sh scripts/device/observe-device.sh 146
```

The [script](../scripts/device/observe-device.sh) verifies the SHA-256 of the ARM build and launches it in a separate `/tmp` directory on the device. The allowed duration is 5–300 seconds. To capture a quarter-hour mark for reconciliation, start recording two minutes before the boundary. `target/cgs1-live.*` will retain the log, the temporary directory path, and a separate `samples.sqlite3` database. Before deleting the database from the device, the script verifies the SHA-256 of the copy, runs `quick_check`, and reads the measurement summary. If the USB connection drops, check the directory from `device-path` and the partial `events.log.raw` log, if one remains.

The [observation code](../src/live/mod.rs) selects three threads by name in the single `/data/bin/SnowApp` process. It uses `strace` to trace only `read` calls. Tracing can affect latency, so its duration is limited. The [decoder](../src/live/trace.rs) checks thread IDs and device paths, reassembles partial CO₂ responses, and verifies CRC. It sends no repeat requests to the sensors. This mode has no HTTP, MQTT, control commands, or writes to `Snow.db`.

In the `observations` table, `at_ms` is Unix time in milliseconds by the device clock. `raw` is the source value, `value` is the Rust processing result, and `unit` is the unit of the result. For temperature and humidity, `ready=1` requires 20 consecutive pairs with no gap longer than three seconds. For TVOC, this flag means successful decoding. Warm-up state is not determined separately.

Initial heating corrections are taken from `temp_fix.ini` if it is no older than 600 seconds. Display state is estimated from brightness, Wi-Fi from `operstate`, and the `m_CurrentMA` field from battery voltage in mV. In the new build, the filter input is zero when the display is off and equals the backlight level plus 10, capped at 1000, when it is on. The zero CPU load input was confirmed [from the SnowApp code](LIFECYCLE.md#heating-correction-on-restart). The brightness value in thermal model records already includes this correction. Do not add 10 again during playback. S8 and TVOC use default corrections. Settings from other firmware or another unit will require separate reconciliation.

## Comparing readings with history

The [comparison script](../../tools/diagnostics/src/compare.rs) accepts only local files. Use a consistent copy of `Snow.db` on the Mac, taken after recording the quarter-hour mark. The script opens the databases read-only, checks their integrity, and by default selects the last quarter-hour boundary in the recording. For each metric, it takes the last sample at the boundary or within the preceding 6 seconds. If the filter has lost readiness by that moment, the point is skipped. The difference is computed as Rust minus SnowApp. In single mode, exit code 0 means all four pairs are present. Discrepancy magnitudes are shown in `delta`.

```sh
sh ../tools/run.sh compare-live "$capture/samples.sqlite3" "$copy/Snow.db"
```

### 24-Hour Reconciliation

A single window requires observations at 96 consecutive boundaries and a history copy from the same device for the same period. The stock history holds 96 points. Take the consistent copy after the last recording, before the next quarter-hour displaces the first one. For each observation, a short capture started with enough lead time to fill the filter is sufficient. A single session is still limited to 300 seconds. Direct polling files are not suitable, because in that mode Rust owns the sensors.

The `$day` directory must contain only captures for the target window. `$end_s` sets the last boundary, inclusive, in Unix seconds, a multiple of 900. For example, for December 15, 2026 at 14:30 MSK this is `1797334200`.

```sh
sh ../tools/run.sh compare-live --day-ending "$end_s" \
    "$day"/*/samples.sqlite3 "$copy/Snow.db" > "$day/report.json"
```

`slots` lists all 96 moments from `end_s − 95 × 900` to `end_s`. `observed_slots` counts the boundaries inside captures. For each channel, `summary` gives the counts of stock values, usable observations, pairs, and exact matches, the maximum absolute difference, and the greatest age within a pair. For an empty sample, the maximums are `null`.

In 24-hour mode, exit code 0 means 96 exact matches for each of the four channels with no PM2.5 readings. Code 1 keeps the report for analyzing gaps and discrepancies. Code 2 means an input data error, including two captures of the same boundary. Shifting the series, substituting a neighboring point, or rounding to obtain matches is not allowed. The script does not establish file provenance. When collecting, verify the device, version, calibration, corrections, power, and warm-up state.

| Channel | Comparison condition for a single sample |
|---|---|
| CO₂ | Integer ppm with identical corrections. An exact match is expected |
| Temperature and humidity | Compare after the 20-pair filter fills and stock rounding to 0.1 °C or 0.1 percentage point. The reconciliation uses the stored number without re-rounding |
| TVOC | Compare fractional ppb after warm-up with the same baseline and corrections. Rounding to the display string would hide the difference |
| PM2.5 | `--observe` has no ttyS2 thread. If the stock history contains at least one concentration, including zero, the 24-hour check of four channels with PM2.5 off fails |

Six seconds cover several polling cycles. They limit the age but do not guarantee the same sensor read phase. A discrepancy with a neighboring sample must be checked against the log. A universal value tolerance for different polling moments has not been established yet.

For the [separate PM2.5 check](../tests/serial.rs) with K = 1 and zero user corrections, the stock algorithm model gives bounds for the difference **SnowApp minus Rust** of −0.55 to +1.54 µg/m³ for inputs up to and including 287, and −0.55 to +0.55 above that. The terms come from a random addend of 0…0.99 and two roundings with errors up to 0.05 and 0.5. The test allows an extra 0.0001 for floating-point computation and sweeps inputs from 0 to 999 in steps of 0.01. The bounds apply to a single frame with identical calibration. Other devices require physical verification.

### Checks without a device

```sh
sh ../tools/run.sh check-compare-live
cargo test --release --locked --offline --test serial particles_same_frame_factory_rounding_envelope
cargo run --release --locked --offline --example reference
```

The [comparison tests](../../tools/diagnostics/src/compare.rs) create temporary databases, including a set of 96 short captures. The [archive check](../examples/reference.rs) uses a genuine backup from December 14. After writing through Rust, closing, and reading SQLite back, all 96 timestamps, 384 values, and 96 PM2.5 gaps matched in both history variants, the original and the display variant without corrections. This verifies storage of already processed values. For an independent sensor comparison, one synchronized observation of four channels with the SnowApp result from December 15 has been kept, shown below.

## Checking for a busy port

The separate [`--probe-co2`](../src/live/probe.rs) mode is intended for a single S8 request on an already powered and released `/dev/ttyS0`. It checks the sensor type, device 4:64, lock files, SnowApp and watchdog.sh processes, and open descriptors in `/proc`. It repeats the check after opening and before the request. It uses [UART](../src/sensors/uart.rs) locks and parameter restoration. It does not stop services, remove other processes' locks, or change power on its own. These checks do not replace a managed port handoff and timed return.

## Results on the device

**Display, API, MQTT and SQLite agree.** At several quarter-hour boundaries, the last `/v1/state` response before the boundary matched the SQLite row on all active channels. Home Assistant received the same values over MQTT, within about 0.1 s of clock difference. A capture of the active DRM buffer with the [capture utility](../../panel/examples/scanout_snapshot.rs) showed the same five values as the API read 5 ms earlier. TVOC on the display is ppb divided by 218.77, like the stock firmware. `/dev/fb0` is not the displayed buffer: the panel uses a separate DRM buffer.

**Supervision.** A panel stopped with `SIGSTOP` is replaced 12 s after its last heartbeat, and the collector keeps running. A stopped collector ends the session: the supervisor terminates both programs, starts stock SnowApp, restores the original `start.sh` and removes `keep`, so autostart stays off until the pair is [restored](APPLIANCE.md#restoring-a-pinned-pair-after-a-fallback). No quarter-hour was lost.

**PM2.5 session change.** Turning the sensor off and on within 0.5 s starts a new `pm25_run`, and no sample from the previous session appears.

**Clock jump.** A 60 s system time jump is not accepted: `now_ms` keeps advancing normally, `clock_trusted` becomes `false` and returns to `true` 2 s after the jump is undone. Polling continues without restarts. Crossing a quarter boundary with a shifted clock has not been tested on the device.

### Repeat check

1. Save `make status`, `make verify`, `sh tools/run.sh appliance-upgrade status`, and `sh tools/run.sh appliance-upgrade pins`. Check the actual assignment via `next` and checksums. The upgrade directory number by itself says nothing about the next boot.
2. Run `sh tools/run.sh appliance-panel check` before switching the panel. `make panel` replaces only the running panel, closes the web session, and opens the home page. With web access enabled, the HTTPS key and certificate may be written to `/data/.local-air` even when the panel runs from RAM.
3. Verify that the certificate IP matches the `wlan0` address, HTTPS availability, mode 0600 on `web-key.v1` and `web-cert.v1`, and that `/api/settings` without login returns 401.
4. Update the collector and launch script only together with a verified pair, following the [instructions](APPLIANCE.md#updating-the-collector-and-panel-together). If `pins` reports an unknown base, verify it against the original kit before changing [pins.txt](../../tools/appliance/pins.txt).

## Independent polling on the test rig

The [station loop](../src/live/direct.rs) pumps independent sensor results, checks the active [run session](../src/live/direct/session.rs), then publishes a cycle through the [publisher](../src/live/direct/publisher.rs). The publisher pins the appliance's saved display profile for calibration, PM2.5, clock and history. The run session owns trial accounting, heartbeat checks and shutdown completion.

Check of the [sensor handlers](../src/live/direct/runner.rs) on a virtual CGS1. The `station()` loop works with the physical `/dev/ttyS0` (4:64). The [stand test](../src/live/direct/tests.rs) runs the same handler threads, sample processing in `Station`, the `publish_cycle` function and a real SQLite archive. Scheduled fake reads replace the sensors. The threads start 0.5 s after the cycle timer so that no attempt coincides with a cycle. From the project directory:

```sh
make stand-runners
```

For the host check of the collector and the same independent-runner scenario, run:

```sh
cargo test --locked --offline -p air-service --lib --bins --tests
cargo test --locked --offline -p air-service --lib live::direct::tests::stand_independent_runners_delays_hangs_and_quarter_boundary -- --ignored --exact --nocapture
cargo xtask arm-check
```

The host suite and the independent-runner scenario pass, and the ARM device path compiles. The scenario verifies that a delayed CO₂ answer cannot replace the sample selected for the quarter-hour slot, stalled channels expire independently, and resumed runners deliver fresh readings.

ARMv7 ran under QEMU with a Cortex-A7 model, a quota of 2.8 ms out of 4 ms (0.70 CPU), and a 220 MB memory limit. The root was read-only, and there was no network. The full set of 232 library tests is then run on ARM without a quota. The supervisor tests run shell scripts and are tuned for Mac speed: with a 0.70 quota, three of them do not fit within their limits, although the supervisor code did not change.

| Time | Event | Result |
| --- | --- | --- |
| 0–5 s | S8 not responding since startup | Temperature, humidity, and TVOC are published from 2 s, CO₂ has no number |
| 6 s | S8 response | CO₂ 400 ppm, age 1002 ms |
| 8 s | S8 checksum error | Stays at 400 ppm with the previous `sampled_ms`, `failures=1` |
| 12 s | Cycle 1 s before a quarter boundary, S8 response delayed by 2 s | The quarter slot recorded 408 ppm from the previous sample, not the late 410 ppm response |
| 18 s | TVOC silent for 5.5 s | The TVOC number is still shown |
| 20 s | TVOC silent for 7.5 s | Only TVOC is `stale`, CO₂ and climate keep updating |
| 28–32 s | All handlers stopped | All channels `stale`, gaps in history. After 10 s of silence, the station stops sending the heartbeat to the supervisor |
| 34 s | Handlers resumed | CO₂ and TVOC returned without a restart. After the 12 s pause, the heater warm-up started over |

Cycle delay under QEMU did not exceed 80 ms. On the same test rig, `make stand-check` with a simulated station and the ARM panel passed: `PASS "warm"` and `stand::replay_lcd`, peak memory 55 MB.

Stopping processes under supervision, PM2.5 session change, and clock changes are covered by their own tests and were checked on the device.

## Readings match SnowApp

Over the same quarter-hour, Rust and SnowApp produced identical CO₂, temperature, humidity and TVOC values from the same raw sensor data, with zero difference before rounding. A single match in time does not prove accuracy under changing conditions, after sleep, or after a restart. `--probe-co2` refuses to open `/dev/ttyS0` while `LCK..ttyS0` is present.

## Direct S8 check and automatic rollback

A single S8 request from [Rust](../src/live/probe.rs) through `/dev/ttyS0` returned 849 ppm between stock readings of 847 and 852 ppm, with no reset or calibration.

The [device script](../scripts/dev/co2-trial.sh) and the [Mac launcher](../scripts/dev/run-co2-trial.sh) are designed for this unit with power connected, PM2.5 off, and verified SnowApp and watchdog versions. To check with test processes from the `station` directory, run

```sh
sh scripts/arm-cargo.sh build --release --offline --locked
sh scripts/dev/run-co2-trial.sh failure
sh scripts/dev/run-co2-trial.sh timeout
```

Both scenarios passed on the device. After the error with code 42, the test supervisor process resumed immediately. The timer terminated the hung worker process after 9 seconds. In both cases, a test process acted as the watchdog. System processes kept running.

**The `sh scripts/dev/run-co2-trial.sh live` command interrupts the UI and can start a new TVOC warm-up.** Do not use it for regular polling. Autostart does not change. The script checks power, app and parent identity, process age over two minutes, port owner, and absence of tracing. It runs in a separate session in `/tmp`. The Mac receives the log in `target/co2-trial.*`. If USB drops, first check the log from `device-path` and the port owner, and avoid rerunning blindly.

1. Before the watchdog is suspended, a separate process with a timer starts. On a normal worker exit or an error, supervision resumes immediately. After 9 seconds, the timer stops the hung worker process, waits for resources to be released, and resumes the watchdog. The nine seconds bound the time until intervention, and loading the UI takes additional time. If the kernel hangs or the timer itself is killed, this measure does not guarantee recovery.
2. In the first trial, `SIGTERM` did not terminate SnowApp. Polling was canceled, and the same process kept running. On retry after three seconds, a forced exit was applied, following the dashboard installer. Before that, the process is suspended, and the PID, path, start time, and absence of the SQLite journal, WAL, and database lock are rechecked. If the check fails, the original app and the supervisor are resumed.
3. The probe request is allowed only with the parent stopped and the child process terminated, with the expected names, PIDs, parentage, and start time. A leftover Qt file is allowed only for that terminated process. Lock files are not deleted. Rust repeats the owner check before and after opening the port, and then before the request.
