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

## On-Device check of the December 16 changes

USB check at 22:32 MSK after commits `143e9ab`…`73c22b3`. Commands `make status`, `make verify`, and `sh tools/run.sh appliance-upgrade status` confirmed that `appliance` was running, `keep` was active, and the history held 116 quarter-hours. The base pair `b9247e70` and `ec49cd86` was assigned for boot. `796d761e` was running in RAM. The `upgrade-04/next` directory was marked `legacy`, and `upgrade-05/previous` was marked `retained`. No pair switch was staged. The temporary `ln -f` check in RAM passed. The routing table has a default route via `wlan0`.

At 22:40 MSK, panel `adcc8a04` from the USB kit with the device's resources was launched via `appliance-panel dev --display`. The current collector process and boot ID were preserved. Checksums of the display, MQTT, and weather profiles, the main manifest, and both launch files matched. At 22:41, all 116 export points matched before and after the replacement. Polling and output counters increased, and the panel switched to the summary. At 22:45, a 117th point was added and all 116 previous records were preserved. On the Mac, the `make preview-check USB=1` check received a new measurement from the CGS1. The LCD was not visually checked.

Via ADB, we verified mode 0600 on the `web-key.v1` and `web-cert.v1` files, that the certificate address matches `wlan0`, and that the SHA-256 of the served certificate matches the stored DER. Over HTTPS, the home page and `/api/session` returned 200, and `/api/settings` without login returned 401. Two parallel clients received six 200 responses from the home page and the session page. The private key stayed on the device.

### Repeat check

1. Save `make status`, `make verify`, `sh tools/run.sh appliance-upgrade status`, and `sh tools/run.sh appliance-upgrade pins`. Check the actual assignment via `next` and checksums. The upgrade directory number by itself says nothing about the next boot.
2. Run `sh tools/run.sh appliance-panel check` before switching the panel. The `make panel` command replaces only the running panel, closes the web session, and opens the home page. With web access enabled, the HTTPS key and certificate may be written to `/data/.local-air` even when the panel runs from RAM. The `make panel-base` command launches the base version, which may differ from the previous panel in RAM.
3. Verify that the certificate IP matches the `wlan0` address, HTTPS availability, and permissions on the key and certificate files. Check the history and collector continuity again. Separately check touches with browser tabs open and fingerprint persistence on relaunch at the same IP.
4. Update the collector and launch script only together with a verified pair, following the [instructions](APPLIANCE.md). After a reboot, repeat step 1. If `pins` reports an unknown base, verify it against the original kit on the computer before changing the `current` and `previous` lines in [pins.txt](../../tools/appliance/pins.txt). Cleaning up copies is not part of the check.
5. On the test rig, check collector relaunch with the panel running and robust time changes on the `station clock step accepted` event.

## Independent polling on the CGS1, December 17, 2026

Checks on the device after the [pair update at 10:25](APPLIANCE.md#pair-update-on-december-17-at-1025-msk) with collector `7218a129` and panel `609f7b76`.

**Quarter-hour boundary 10:45.** From 10:44:52 to 10:45:08, `/v1/state` was recorded once per second. The last response before the boundary, at 10:44:59.086, contained CO₂ 790 ppm, temperature 22.2 °C, humidity 32.3 %, and TVOC 630.43. The SQLite row for 10:45 matched it on all four channels. Sample age in the API was about 1.3 s. PM2.5 was off, with a gap in the history. The display shows the same snapshot, but its frame was not saved separately. MQTT was not reconciled at this boundary: the broker returned `auth_rejected` for the login from profile revision 3.

**Quarter-hour boundary 11:00 with MQTT.** After the login was changed in the profile (revision 4), the collector connected to the broker at 10:53:57. Reconciliation used the device API, the SQLite row, and the Home Assistant history, which receives entities over MQTT. CO₂ 911 ppm, temperature 22.9 °C, and humidity 34.8 % matched in all three sources. For TVOC, the SQLite row contains 654.34, as did the API at 10:59:59.461, while Home Assistant received the next sample, 656.54, at 10:59:59.937 by its own clock. The API showed it at 11:00:00.566. The discrepancy is within the clock difference between the device and the Home Assistant server, about 0.1 s. PM2.5 is off, and the Home Assistant entity is `unavailable`. The display frame was not saved separately.

**11:15 boundary with PM2.5 and a frame capture attempt.** At 11:14:59.158, the API showed CO₂ 728 ppm, PM2.5 11.34 µg/m³ (session 5), temperature 22.7 °C, humidity 33.6 %, and TVOC 589.64. The SQLite row for 11:15 matched on all five channels. `/dev/fb0`, read at the same moment, was empty: the panel outputs the image through a separate DRM buffer (`fb=16`), and fb0 is not shown on the display. The display was in screensaver mode at that moment. Capturing the display over USB requires a separate utility that reads the active DRM buffer.

**11:45 boundary with a display capture.** The [capture utility](../../panel/examples/scanout_snapshot.rs) read the active DRM buffer (`fb=15`) at 11:44:59.501. At 11:44:59.816, the API showed CO₂ 781 ppm, PM2.5 9.93 µg/m³, temperature 21.9 °C, humidity 37.8 %, and TVOC 1173.85. The SQLite row for 11:45 matched on all five channels. The display was in screensaver mode with a 11:44 flip clock. It shows colored level indicators instead of numbers, so the display numbers cannot be compared with the API. Matching numbers at a boundary requires the readings page in active mode. The capture and the API response are saved in `station/recordings/snapshot-20261217/`.

**Display and API at 11:46:52.** The readings page was active. The API was read 5 ms before the DRM buffer capture and 270 ms after it, and both responses were identical. The display showed CO₂ 780 ppm, PM2.5 11 µg/m³ (11.34 in the API), humidity 37.6 %, temperature 21.9 °C, and TVOC 5.107 mg/m³. TVOC in the API is 1117.28 ppb, and the panel divides it by 218.77, like the stock firmware. All five values matched. Together with the API and SQLite checks at the 10:45, 11:00, 11:15, and 11:45 boundaries, this completes the display, API, MQTT, and SQLite cross-check.

**History retention and supervision.** After the reboot, the `--after` check confirmed all 163 previous quarters and the new 10:30 record. The session stayed `ready`, and boot stayed pinned.

**Panel stop.** At 10:38, the `air-display` process was stopped with `SIGSTOP`. After 8 s, which was 12 s after the last heartbeat, the supervisor terminated it and started a new panel. The collector and supervisor processes did not change, the cycle and frame counters kept increasing, and the display page and mode were restored.

**PM2.5 session change.** Taps were injected by writing `fts_ts` events to `/dev/input/event0`: a swipe to the quick menu, "Menu", scroll, "PM2.5 sensor", toggle. Turning it on started session `pm25_run=3`, and the first sample arrived in under 5 s. The sensor was then turned off and back on with a pause of about 0.5 s. The API showed `disabled`, then `preparing` with `pm25_run=4` and no value, and then fresh samples of 0.0 and 7.1 µg/m³. The value 16.98 from session 3 did not appear. After the check, PM2.5 was turned off, and `pm25_enabled=false` and `pm25_run=4` were saved in `display.json`.

**Collector stop.** At 13:01:14, the `local-air --station` process of the `0b03586b`/`7218a129` pair was stopped with `SIGSTOP`. After 12–13 s, the supervisor terminated the panel, after 16–17 s the collector, and then exited itself, and after 19–20 s the stock SnowApp started. The safeguard also restored the original `start.sh` and removed `keep`, so a reboot over USB led back to SnowApp instead of the pair. If the collector fails, automatic startup stays disabled across reboots. The pair was restored and pinned at 13:12 with a one-time `launcher` assignment ([recovery](APPLIANCE.md)), `make verify` passed at 13:15, and all 175 quarter-hour intervals are in place. There is no gap in the history: no quarter boundary fell between 13:01 and 13:12, and the 13:15 quarter was recorded.

**Clock change.** At 13:22:55, the device system time was moved 60 s forward with `date -s`, and 11 s later by `/proc/uptime` it was set back. The RK816 was not touched. While the time was shifted, the collector did not accept the jump: `now_ms` in the API kept increasing by about one second per step, `clock_trusted` became `false`, and `time_sync` became `checking`. Polling cycles continued, and the collector, supervisor, and panel processes did not restart. 2 s after the rollback, `clock_trusted` was `true` again, and by 13:30:24 synchronization finished (`synced`, source `public`). After the 13:30 boundary, `make verify` passed: 176 quarter-hour intervals, a new one for 13:30, and the RK816 matched Linux. The jump did not cross a quarter boundary, and crossing a boundary with a shifted clock was not tested on the device.

## Independent polling on the test rig, December 17, 2026

Check of the [sensor handlers](../src/live/direct/runner.rs) on a virtual CGS1. The `station()` loop does not run in Docker: the station works only with a real `/dev/ttyS0` (4:64). So the [script](../src/live/direct.rs) runs the same handler threads, sample processing in `Station`, the `publish_cycle` cycle function, and a real SQLite. Scheduled fake reads replace the sensors. The threads start 0.5 s after the cycle timer so that no attempt coincides with a cycle. From the project directory:

```sh
make stand-runners
```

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

Not tested on the test rig: stopping the collector and panel processes under supervision, PM2.5 session change, and clock change. These are covered by the supervisor, PM2.5, and clock tests. The changes have not yet been run on the CGS1.

## December 15, 2026, 14:30 MSK

In 146 seconds, Rust received 67 S8 frames, 73 SHT3x pairs, and 73 TVOC samples. No decoding errors were logged. The separate database has 286 rows, with 54 ready samples each for temperature and humidity. The checksum of the `Snow.db` copy on the Mac matched the SHA-256 on the device before and after the transfer. `quick_check` returned `ok` for both databases.

| Metric | Sample age, ms | Raw value | Rust | SnowApp |
|---|---:|---:|---:|---:|
| CO₂, ppm | 1422 | 828 | 828 | 828 |
| Temperature, °C | 365 | 25.111 | 22.8 | 22.8 |
| Humidity, % | 365 | 29.458 | 33.8 | 33.8 |
| TVOC, ppb | 1366 | 518 | 287,889 | 287,889 |

The numbers in the table are rounded for readability. Compared before rounding, all four differences are zero. PM2.5 is off, and there is no record for this quarter. A single match in time does not prove accuracy under changing conditions, after sleep, or after a restart.

In a separate check, `--probe-co2` exited with code 1 while `LCK..ttyS0` was present. The `open` and `openat` trace showed no opening of `/dev/ttyS0`. The PIDs of SnowApp and the HA service stayed the same, and the three threads had `TracerPid=0`.

## Direct S8 check and automatic rollback

On December 15 at 14:38 MSK, one S8 response was received on the CGS1 through `/dev/ttyS0`. The stock value before handing over the port was 847 ppm, [Rust](../src/live/probe.rs) received **849 ppm**, and 852 ppm was observed after SnowApp started. These are sequential measurements. The response passed the length, status, and CRC checks. There was no reset or calibration. Rust used the already powered sensor.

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
4. During the successful run, the watchdog was suspended for 3.46 s. 0.13 s passed between the old app exiting and supervision resuming. Watchdog PID 191 started SnowApp PID 7245 instead of 254. The parent, UART, touch input, new CO₂ values, Wi-Fi, and retention of the HA service PID were verified. ADB briefly lost the device and then recovered. On the `Snow.db` copies before and after the test, `integrity_check` returned `ok`, and the 14:30 record was retained. The installed app and launch files kept their checksums.
5. The initial check after the successful request returned code 9 because it also expected `ttyS2`. After startup with `pm25_enabled=false`, this port is not open. The stale `LCK..ttyS2` file with PID 254 was left untouched. The corrected `verify` check passed on the same process without another restart. The TVOC startup log records a successful baseline restore and a 720 s preparation. A separate test of the emergency rollback with a real stopped SnowApp and a hung program was not performed.
