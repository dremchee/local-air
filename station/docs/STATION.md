# Local history and sensor startup on the CGS1

The profile applies to a verified CGS1 with an S8, SHT3x, and voc_sgpc10. PM2.5 is enabled in the standalone device settings. Separate conditions apply to the handoff-from-SnowApp tests described below. The [Rust service](../src/live/direct.rs) can start the sensors on its own. The production device has [standalone startup with egui](APPLIANCE.md) enabled. Rust collects data only while the service is running. Its database stays on the device after exit.

The [supervision, Wi-Fi, and readings publishing](NETWORK.md) mode was added after the first station test. Autostart was not changed in the initial installation test.

## What is installed

[Memory, partitions, and sensor wiring](../../HARDWARE.md) · [Copies of early builds on the Mac](APPLIANCE.md#moving-older-builds)

| Path on the device | Purpose |
|---|---|
| `/data/.local-air/appliance/air-service` | Sensor service and supervisor |
| `/data/.local-air/appliance/air-display` | LCD and web panel |
| `/data/.local-air/appliance/original` | Saved startup script |
| `/data/.local-air/history.sqlite3` | SQLite with identifier `LAH1` and version 1 |
| `/data/etc/Snow.db` | Separate SnowApp database. Rust does not modify it |

`/data` is a persistent ext4 partition on `/dev/rknand_data`. The `.local-air` directory is owned by root with mode 0700. For a new database with a 4096-byte page size, the 512-page limit equals 2 MiB. The SQLite journal uses additional space. The installer checks free space and the program's SHA-256. A storage-only install does not touch the stock startup. Standalone mode is installed separately.

## Reading from the Mac

The examples use the default paths for new USB installations. For an older launcher, check the installed names with `adb -d shell 'cat /data/.local-air/appliance/manifest'`. Wi-Fi updates preserve those names.

```sh
adb -d shell '/data/.local-air/appliance/air-service --device-history'
adb -d shell '/data/.local-air/appliance/air-service --device-history 24h'
adb -d shell '/data/.local-air/appliance/air-service --device-history 30d'
```

Without an argument, the command offers an integrity check, the quarter count, and the four most recent records flagged `quarter`. Time series contain only quarter-hours, ordered oldest to newest. `24h` has 96 positions, and `30d` has 30 Moscow calendar days with the minimum and maximum of each channel. For the command and for a request without parameters, the day boundary remains UTC+3. Missing points and readings during warm-up are represented as `null`. Windows are counted from the device clock, so after a long idle period the chart may go empty.

### Local dates on charts

At a quarter-hour boundary, the API time can move into a new interval before the write to SQLite. In the updated collector, the `/v1/history/display/24h` and `/v1/history/display/30d` responses contain `history_pending: true` at that moment. The flag persists when a write is deferred because the database is locked. The [panel](../../panel/src/app/history_loader.rs) keeps the previous chart and retries the request after two seconds. On first open, the loading indicator stays up. Once the collector has finished processing, the field is absent. Real gaps in the history still remain empty. This check requires both updated programs.

**Transition to December 17, 2026, MSK.** On a CGS1 running collector `2bc72504` before the fix, nine `display/24h` responses stamped from +28 to +1802 ms contained `null` in the new CO₂ cell. At +2006 ms the value became 932 ppm. SQLite gained a 122nd quarter with a measurement taken 110 ms before midnight. Comparison with a pre-midnight export confirmed that 121 records were intact. On the 24-hour and 30-day windows, the overlapping intervals of all seven series matched. The calendar with 31 boundaries and fixed UTC+3 gave identical results for raw and display values. Between snapshots the in-RAM panel was replaced, and the collector kept running. This is an API and SQLite check. Verification on the LCD after fix `5bfb842` is still pending.

**ARMv7 emulation, December 17.** 39 archive and measurement-stream tests and 9 chart-loading tests passed. In a separate check on synthetic data, an SQLite reader held a transaction during the first write attempt after midnight MSK. The collector deferred writing the point measured 110 ms before midnight. The panel loader received the collector's saved HTTP responses for both windows. While the database was busy, the charts kept showing 917 ppm. Two seconds of simulated time after the lock was released, the retried request showed 932 ppm in the last cell of both charts. Responses without `/display/` did not contain the service field.

The [panel](../../panel/src/ui/settings/datetime/calendar.rs) stores time zone rules. They are used offline. For each measurement, the timestamp in the database remains the original UTC instant. On the display, the manual offset is added to it and the local time for that date is determined. Changing the zone does not require an SQLite migration. The daily window keeps the last 96 quarter-hour intervals, including both occurrences of a repeated hour. For a selected point in such an hour, the GMT offset is shown.

In build `f3b88f92`, the physical collector reports `history_day_starts=true` in `/v1/state`. For `GET /v1/history/30d?day_starts_s=…`, the panel sends 31 comma-separated UTC timestamps in whole seconds. These are the starts of 30 local days plus the exclusive boundary of tomorrow. The manual offset is already applied to the boundaries. The current instant must fall in the last interval. Allowed day length is 20 to 28 hours, up to 31 × 86400 seconds in total. The [collector](../src/history/archive.rs) returns the same boundaries in `day_starts_s`, the start of the first and last day in `start_ms` and `end_ms`, and also `step_ms=null`. POA and PMV minimum and maximum are computed from per-quarter indices. Empty intervals stay empty. The panel validates the response, requests a new window at midnight, and keeps the selected date while scrolling.

For compatibility, `history_day_offset=true` and `GET /v1/history/30d?day_offset_s=20700` with a fixed UTC+05:45 offset are supported. Whole-second values from −86399 to 86399 are allowed. Requests without the parameter, `--device-history`, and the SQLite `daily` diagnostic view use Moscow dates. A `30d` response without the parameter contains `default_day_offset_s=10800` so the client can see which calendar was used. The `day_offset_s` field is not sent in such a response, because the panel treats it as a sign of an explicit request. The collector has no separate time zone setting. Stored data does not depend on it. The panel keeps this variant for the standard Moscow profile without a manual offset and for an old collector lacking both flags.

For long days, up to 2976 most recent quarters are stored, including the current slot. On write, rows strictly earlier than `slot_ms - 31 × 86400000 + 900000` are deleted. The intermediate fixed-offset variant stores 2880 quarter-hour intervals. The old build on the CGS1 deletes data at Moscow midnight. The already-deleted part of the first day cannot be recovered by updating.

On December 16, 32 distinct fixed offsets from the menu and five additional second-precision offsets were verified on the Mac against 31 quarter-hour intervals. Then, on a 32-quarter copy, a request with calendar boundaries was built for each of the panel's 81 entries, computed in Rust, and the response passed back to the panel. All dates matched an independent Python calculation via `zoneinfo`, and all seven series matched a separate grouping over SQLite. For Moscow, a manual offset of 7 seconds was also used. Test data covered 23- and 25-hour days, repeated time, window refresh with the selection kept, gaps, and write rollback. The new ARM files are in `target/calendar-arm` of each project. At 10:01 the new pair was started on the CGS1. The physical appearance of charts when the zone changes is checked separately.

The [history check](../../tools/telemetry/src/history.rs) also reports the age of the TVOC baseline and of the saved heating correction as of the snapshot. For heating, eight numeric fields are checked to be within −10 to 10 and the age to be under 1800 seconds. The `valid` status means the data is usable for restoration when the clock is reliable. Actual application of the correction on the first poll requires a separate check.

### Exporting history in ISO 8601

A command run from `station` saves a verified copy of the 15-minute records to a new file on the Mac. The name must not already exist. The `recordings` directory is meant for private recordings.

```sh
sh ../tools/run.sh appliance-history --export-iso "recordings/history-$(date +%Y%m%d-%H%M%S).json"
```

The JSON contains `units` and a `points` array with five measurements. Gaps are kept as `null`. In each point, `slot_ms` and `observed_ms` are the boundary time and the actual measurement time in Unix milliseconds. `slot_utc` and `observed_utc` are the same two instants in RFC 3339 format with milliseconds and a `Z` suffix. For example, for the boundary `2026-12-15T22:30:00.000Z`, the CGS1 used the measurement `2026-12-15T22:29:58.790Z`. In Moscow time this is already December 16. The file is created with mode 0600. The profile, keys, and TVOC baseline are not included. In a check of 32 points, both timestamps were restored from strings losslessly in every case.

### Checking charts against the device database

In standalone startup, the `sh ../tools/run.sh appliance-history` command over USB reconciles five series against a temporary copy of SQLite. In the version with indices, current POA and PMV and both additional series are also checked. For each chart, values and gaps across 96 quarter-hours, the minimum and maximum for each of 30 days, and the boundaries of both intervals are compared. The [history check](../../tools/telemetry/src/history.rs) uses the station library to compute indices for each quarter-hour and independently groups the results by Moscow day. This check and the tests require Cargo and already downloaded dependencies.

The `TVOC baseline` field shows the state, time, and age of the saved baseline. The baseline value itself is not included in the report. If the database checksum changed, a non-empty transaction journal appeared, or the processes changed, repeat the check after the write completes. Reconciliation tests on the Mac are run with `sh ../tools/run.sh test telemetry history`.

### Verifying recovery after an interrupted write

In the new build, [history writing](../src/history/archive.rs) saves readings, PM2.5, the quarter's display corrections, and the temperature filter state in a single transaction. If the collector picked a sample before the quarter boundary, the heating estimate comes from the same cycle. On an SHT3x error, the previous estimate with its original time is kept. The TVOC baseline is saved on its own schedule.

On the Mac, the [recovery test](../src/history/archive/tests/restart.rs) kills a child process before and after COMMIT. Each case is tested separately for a new quarter with deletion of expired records and for replacing the checkpoint in the current interval. For the before-COMMIT check, it calls [SQLite page flush](https://sqlite.org/c3ref/db_cacheflush.html) inside an open transaction. The test confirms that the main file was already modified and a rollback journal remained on disk. Read-only mode refuses to open this database. When the collector opens it normally, SQLite restores the previous contents byte for byte. Do not delete the `history.sqlite3-journal` file manually. The database stays in rollback journal mode (`journal_mode=DELETE`), without `-wal` and `-shm` files. The recovery check, snapshots by SHA-256 of the main file, and write-free reads all rely on this.

HTTP history reads open a separate connection and can delay the collector's COMMIT. During sensor polling, the SQLite lock wait is limited to 100 ms. When opening the database and before the final write, the limit is 2.5 s. If the database is busy (`SQLITE_BUSY` or `SQLITE_LOCKED`), the quarter stays in memory. The collector retries the write over the next five cycles, about 10 s. A longer lock while writing a quarter makes the collector exit with an error. A request for the initial checkpoint or a save on power change is retried with fresh data in a cycle with reliable time. On normal shutdown, the checkpoint includes the deferred quarter. Tests `busy_quarter_is_retried_and_flushed_once_the_reader_finishes`, `exact_busy_quarter_survives_until_the_final_checkpoint`, and `persistent_contention_becomes_an_ordinary_error` are in [archive.rs](../src/history/archive.rs).

In the second case, the process was stopped immediately after COMMIT and after the next measurement was received into memory. The committed point remains, and the unwritten sample does not turn into a new quarter. In all four cases, the following passed: `integrity_check`, reconciliation of raw and corrected values, PM2.5, the checkpoint, heating parameters with their timestamp, the profile, and the TVOC baseline. After a restart, new points can be written. For the time check, the database reader accounts for the actual moment of the last observation, including the checkpoint.

When the page count is limited, the collector first deletes expired intervals and then adds the new point in the same transaction. An insert error restores the deleted rows. The test reproduces `SQLITE_FULL` with an artificially reduced limit and verifies page reuse. If the file system cannot allocate the journal or the database has no expired rows, the write can still fail.

```sh
cargo test --release --offline --locked --lib -- archive::tests::restart live::clock::tests prolonged_outage heat_
```

Test `interrupted_page_writes_recover_and_allow_the_same_quarter` interrupts the write to the main file midway and at the boundary of modified pages while the rollback journal is intact. By default, it creates a test database. To rerun it on your own history, pass the path to a consistent copy of a non-empty database with no uncommitted transactions in `LOCAL_AIR_HISTORY_COPY`. The test only reads the copy's bytes and opens SQLite in a temporary directory.

On December 16, all five recovery tests passed on the Mac and in CGS1 RAM. Eight partial-write variants were checked on a snapshot with 101 records. After rollback, each file matched the original byte for byte, and after the quarter was rewritten, it matched the result of the standard transaction. The snapshot checksum did not change. Flash memory behavior on power loss is tested separately.

On December 16, 96 test quarters and 12 checkpoints were added on the Mac to a temporary copy of the device database. The collector reopened the database after each quarter. The last `slot_ms` boundary was used for the start of the next interval. In that record, the observation time `observed_ms` was 1210 ms earlier. All 480 positions matched, including 32 PM2.5 gaps. The original 33 `readings` records, both `particles` rows, the profile, and the TVOC baseline were preserved. The checksum of the original file did not change.

Physical power removal and ext4 recovery on the CGS1 NAND require a separate test. The local check does not simulate media corruption or an interrupted sector write.

### History preservation during updates

Before scheduling a [prepared update](APPLIANCE.md#updating-the-collector-and-panel-together), run from `station` after verifying the bundle. Each trial needs a new file.

```sh
bundle=PATH_TO_PREPARED_BUNDLE
snapshot="recordings/history-upgrade-$(date +%Y%m%d-%H%M%S).json"
sh ../tools/run.sh appliance-history --before "$snapshot" --bundle "$bundle"
```

The command checks the manifest and launch script against the copy on the Mac. To read two windows from the same database, it runs a temporary copy of the prepared collector in `/tmp` with a verified checksum and the `--device-history` flag. A private file remains on the Mac with readings, measurement times, the boot ID, version checksums, PM2.5 state, and TVOC baseline verification data. Store it together with other private records. During the December 16 trial, five production and seven prepared series matched across 30 quarter-hour intervals, including gaps. At 01:15, a 31st point appeared. A repeat check confirmed all seven series and the preservation of the 30 previous points and their timestamps. The supervisor, collector, and panel PIDs stayed the same.

If the collector advertises `history_display=true`, the `/v1/history/display/24h` and `/v1/history/display/30d` paths are also checked. Each channel is taken from the row with the same quarter time and measurement time. Gaps are not filled, zero is preserved, and corrections are applied before minimums and maximums are computed. POA and PMV are checked against raw values.

In new snapshots, the `display_changes` field stores only the 15-minute intervals in which the readings on the display differed from the raw ones. An empty list means all values matched. During the post-launch check, the utility detects loss, modification, or a newly added correction on a previously saved point. For older snapshots without this field, only the raw readings can be compared across boots.

A version 4 pair update snapshot stores the checksums of `display.json`, as well as `weather.json`, `forecast.addr`, and `mqtt.json` if present. Profile contents are not included in the snapshot. Leave the settings unchanged until both checks complete. If a profile was added, removed, or modified, the check reports a mismatch.

The command reads the prepared bundle from `pair-b/next` and, after a reboot, compares the saved pair against `pair-b/previous`. The legacy `pending-pair` directory is supported. Other paths from the snapshot are rejected. Version 2 is still checked without profile checksums. Version 3 is used for relaunches and single-panel replacement. Version 1 applies to the `upgrade-03` transition and remains archival.

Right after the boot is confirmed, you can run `sh ../tools/run.sh appliance-history --startup "$snapshot"`. The check covers the new boot ID, both pairs of executables, active sensors, the PM2.5 profile, saved 15-minute intervals, and the TVOC baseline. It does not yet confirm that a new point was written.

After a separately authorized transition and a new quarter being written, run `sh ../tools/run.sh appliance-history --after "$snapshot"` with the same file. The check requires a new boot, a pinned launch, the base panel of the new bundle, the previous pair in `previous`, and trusted time. All quarters still retained are compared along with `observed_ms` and empty values. The rotation boundary is determined by the last record, including an intermediate one. TVOC warm-up and the preservation of a more recent baseline are taken into account. A change to the PM2.5 setting between checks requires a separate reconciliation. The commands do not change autostart. On a running device, `--after` was verified to fail on the previous boot. The transition between two installed bundles was verified on the CGS1.

**December 16, transition to `b9247e70` and `ec49cd86`.** After the [update from a USB bundle](APPLIANCE.md#update-from-the-usb-bundle), the `--startup` check confirmed that 101 quarter-hour intervals through 18:45 MSK were preserved. At 19:00, the `--after` check found 102 points. In two ISO exports, all previous records matched. The new sample was taken at 18:59:59.939 MSK and contains 640 ppm CO₂, 20.8 °C, and 34.3 % humidity. PM2.5 was off, and TVOC was still warming up. Both gaps were preserved in SQLite. On poll 361 at 19:02:32, TVOC switched to `collecting`. The `make verify` check confirmed that the RTC matched Linux and that seven API series matched SQLite for both periods. The public time service did not respond during this check (`udp_timeout`).

**December 16, panel replacement in RAM.** After the transition from `ec49cd86` to `796d761e`, the collector process and the checksums of the three profiles were preserved. At 19:15 MSK, the first quarter after TVOC warm-up was added to the 102 previous points. SQLite recorded 609 ppm CO₂, 21.6 °C, 32.4 % humidity, and 1036.07 ppb TVOC. A gap was preserved for the disabled PM2.5. All previous points matched the 19:00 export, and seven series for both periods passed reconciliation.

At 19:30 MSK, `make verify` confirmed 104 quarter-hour intervals and that the hardware clock matched Linux. Across all 104 points, the maximum interval between a sample and the quarter boundary was 1.708 s. Recorded values were 613 ppm CO₂, 21.1 °C, 32.7 % humidity, and 963.41 ppb TVOC. A gap was preserved for PM2.5. Seven series for 24 hours and 30 days were checked.

By 20:45 MSK, 109 points had accumulated. At 20:48 and 20:53, the hardware clock, all seven API series, and filter states were checked on the CGS1. During this time, the TVOC baseline timestamp in SQLite changed from 19:50:31 to 20:50:31 MSK. Sensor recording continued on collector `b9247e70` with panel `796d761e` in RAM.

At 21:00 MSK, two ISO exports from 19:15 and 21:00 matched in all fields for the first 103 points. Seven new records follow at 15-minute intervals, for a total of 110. Each of the seven records has CO₂, temperature, humidity, and TVOC. PM2.5 is disabled and has the value `null` in all seven points. The earliest of these samples was taken 63 ms before its quarter boundary. Linux and RK816 matched again, and seven API series were reconciled for both periods.

**December 16, transition to `2bc72504` and `39965ba6`.** After the [reboot at 22:55 MSK](APPLIANCE.md#permanent-update-on-december-16-at-2255-msk), the 118th point was recorded at 23:00. In it, TVOC is `null` because of warm-up. According to the API, at 23:07:13 on poll 360, 0 ms remained and the status was `preparing`. On the next read at 23:07:14, poll 361 already returned a value in the `collecting` state. Polls 362 and 363 confirmed that readings updated without errors.

At 23:15 MSK, two ISO exports matched in all fields for the first 118 points. The 119th point has CO₂, humidity, temperature, and TVOC. The disabled PM2.5 was preserved as `null`. The sample was taken 110 ms before the quarter-hour boundary. The comparison was made after a software reboot. The check [after a full power-off](../../tools/README.md#verifying-history-after-restarting-with-the-same-pair) remains a separate task.

### Monitoring after midnight on December 16

The [check from the Mac](../../tools/telemetry/src/history.rs) also verifies the partition type and device path in `/proc/mounts`, the LAH1 database ID, and the time of local APIs against `date +%s` on the CGS1 itself. It accounts for the one-second precision of the system command and an allowed last-cycle age of up to 6 s. For quarter hours, `observed_ms` must fall within the last 6000 ms before the boundary or exactly on it. Intermediate session records are excluded.

**December 16, transition to `f3b88f92` and `f423713d`.** The pre-boot snapshot contained 66 quarter-hour intervals through 10:00 inclusive. After launch, `--startup` confirmed that the previous records and the TVOC baseline were preserved. At 10:15, the `--after` command found all 66 points unchanged and a new point observed at 10:14:58.946 MSK. SQLite stored 831 ppm CO₂, 24.9 °C, 31.2 % humidity, 661.63 ppb TVOC, and an empty PM2.5. Seven series for both periods, two fixed offsets, the America/New_York calendar, and both display samples passed. This archive has no quarters modified by corrections. A nonzero correction at a quarter boundary has not yet been physically tested.

The device confirmed the `/dev/rknand_data` partition with ext4 at `/data`. At 00:16 MSK, across 27 quarter-hour intervals, the largest difference between the measurement timestamp and the boundary was 1336 ms. In both samples, values and gaps across five channels matched SQLite. At 00:15, 987 ppm CO₂, 25.9 °C, 34.1 %, and 871.60 ppb TVOC were stored. A gap was stored for the disabled PM2.5. This is a consistency check against the device's system time. RTC accuracy relative to an external reference and preservation after full power removal are tested separately.

With the same collector process 277 and version `1943499e`, the TVOC baseline save timestamp updated from 23:11:02 to 00:11:04 MSK after 3602 s. The value passed the format and age checks. The second save was verified on the installed version. After the update at 10:01, the service accepted the previously saved baseline. The time-loss case was tested on the Mac.

### Clock failure during polling

In the new build, after the startup time check, the [collector](../src/live/clock.rs) compares each Linux timestamp against a prediction from the monotonic clock. The date must be increasing, within 2020–2099, and not older than the saved readings. The allowed deviation from the prediction is 6 s. This tolerance was chosen to guard against time jumps. A large forward jump could prematurely delete history based on the retention period.

If the check fails, `clock_trusted=false` appears in `/health` and `/v1/state`. Once polling starts, the service state in `/health` changes to `degraded`. `now_ms` carries an estimate based on the last confirmed time. The collector continues polling, warm-up, humidity compensation, and supervisor signaling. The display keeps showing fresh values. The readings have no confirmed `sampled_ms`, so MQTT reports the channels as unavailable until the next dated measurement.

At the start of the outage, only the previous confirmed point is written, with the corresponding heating estimate. Missed quarter-hours stay empty. A pending TVOC baseline save resumes on the first eligible cycle. PM2.5 requires a new frame after the clock recovers. Frame age is determined from monotonic time.

On a persistent divergence greater than 6 s, for example after ntpd corrects RTC drift, the collector validates the new timescale. For five consecutive minutes, every reading must increase, match the monotonic clock within 250 ms, and pass the same check as at startup: no earlier than the last confirmed timestamp and the last SQLite record, and less than 31 days after the last record. A gap, an invalid date, or a divergence restarts the count. A one-off jump that returns to the previous timescale therefore dates no measurements. Once the timescale is accepted, `station clock step accepted offset_ms=…` appears in the log and history recording resumes without backfilling the gap. A date more than 31 days ahead still requires a restart or recovery from the panel. Test `lasting_step_is_dated_only_after_five_steady_minutes` in [clock.rs](../src/live/clock.rs).

Test `clock_reset_preserves_pm_history_and_recording_resumes_after_correction` in [archive.rs](../src/history/archive.rs) simulates a clock reset and a backward adjustment after two saved quarter-hours with PM2.5. The database rejects records with an incorrect time. After the correction, recording resumes and the missed quarter-hour stays empty. The real clock was not changed during the test.

### Cold start without a date

In the new local build, the station compares the RTC quarter-hour with the quarter-hour of the last saved measurement. With a gap of 31 days or more by these intervals, the very first write could delete all previous history. In that case, even a steadily running clock does not confirm the date. The collector keeps the old database and continues polling without a date. If the device really was powered off for a month, you need to [restore the date from the panel](#restoring-the-date-from-the-panel). After confirmation and two time checks, the normal retention period applies again. This restriction does not apply to an empty database. This check may miss an RTC error within the retention window.

In the updated standalone mode, an RTC read error, a date outside the 2020–2099 range, or a date earlier than the last SQLite record leaves polling enabled. Checks for the board, profile, port ownership, and stop signals remain in place. A temporary probe and startup via port handoff still require a valid time.

While the date is unknown, both `clock_available` and `clock_trusted` are `false` in `/health` and `/v1/state`. In the station state, `now_ms=0` means the date is missing. Measurement age is computed from the monotonic clock. The collector skips writing readings and saving corrections. Both history windows respond with HTTP 503 and the code `clock_unavailable`. MQTT waits for dated measurements. The heating correction starts from zero, and TVOC goes through the full four-hour warm-up because the age of the saved baseline is unknown.

After a failed clock start, two consecutive valid and increasing Linux readings are required. The difference between their interval and the interval measured by the monotonic clock must be within 250 ms. On an external correction, if the initial time could be read, the new reading must differ from the continuation of the rejected timescale by more than 250 ms. This rules out the clock simply running on after an `hwclock` error and a one-off forward jump. A consistent wrong date is still possible. If in doubt, you can manually check the date and time against another clock. A manual display correction does not change the system clock.

On the first plausible date change, the collector waits one more poll so that an external correction has time to be confirmed. If the clock is frozen or the readings diverge, manual recovery and automatic sync become available again. If the clock resumed correct operation on its own before a manual request was applied, the collector accepts the consistent readings and rejects the now-unneeded request.

After recovery, both flags become `true`. History resumes from new readings without backfilling the gap. If the twentieth cycle passed without a date, the first checkpoint is saved on the next confirmed cycle. The collector does not restart the sensors. On a subsequent brief outage, `clock_available=true` lets the panel keep counting, and `clock_trusted=false` pauses recording.

On a Mac, the startup scenario, a temporary SQLite database with reopening, mock sensors, local HTTP, and the panel were tested. The first pair of ARM builds for startup without a date is in separate `target/cold-next` directories. A hardware RTC reset was not performed.

On December 16, 2026, at about 01:48 MSK, 24 reads were made over USB without changing settings. In every pair, the value of `/sys/class/rtc/rtc0/since_epoch` on the RK816 was exactly one whole second less than the output of `date -u +%s` in Linux. The RTC readings agreed with the Mac clock within a second. The check took about five seconds. It cannot estimate daily drift or whether time survives a full battery discharge. For comparison, the [SnowApp scheme](LIFECYCLE.md#clock-in-snowapp) is described.

### Restoring the date from the panel

Only on a standalone startup without a trusted date does the collector allow a [one-time time entry](../../panel/src/ui/settings/datetime/recovery.rs). In the "Date and time" menu, choose a time zone, open "Set date and time", enter the local date and time, verify the GMT offset, and tap "Set". Entry is also available in automatic mode. The initial value is the first whole minute no earlier than the last SQLite record and January 1, 2020 UTC. This is a lower bound and does not account for how long the device was off. An error toward the future can cause old records to be deleted under the retention period.

The [panel](../../panel/src/device/recovery.rs) and the [collector](../src/live/clock/recovery.rs) exchange files in a private in-memory directory for the current session. The collector updates `clock.offer` every cycle. The `clock.request` request contains the session ID, the offer number, and an integer number of UTC seconds. On stop, an offer change, or an external correction, the request is rejected. The time cannot be set over HTTP or MQTT.

The collector sets the Linux system clock. Immediately after setting it and on the next cycle, it checks that the clock matches the requested time, accounting for the monotonic count and a 250 ms tolerance. Only after two consistent reads does it confirm the request in `clock.result` and resume writing to SQLite. On confirmation, the panel resets the previous display correction. Retrying after an error requires a tap. On a normal startup, a saved manual correction still affects only the display, the schedule, and local chart boundaries.

The [panel](../../panel/src/ui/settings/datetime/recovery.rs) waits up to 12 seconds for a response. It first checks for a response to the current request, then the timeout. If confirmation has already been received, the panel allows up to 12 seconds for the first dated probe. This preserves the hardware clock error warning and prevents the old correction from being reapplied, even if the response arrived right at the timeout boundary. If there is no probe, you can exit the editor. It does not retry the request on its own.

In the new version, after the time is confirmed, the collector [saves UTC to the hardware clock](../src/live/clock/rtc.rs) once via the stock `/sbin/hwclock -w -u` and checks `rtc0/since_epoch` against Linux. The tolerance is one second. On error, the system time remains in effect and the response carries `rtc_saved=false`. The panel warns that the date may be lost after a reboot. For 32-bit BusyBox, a range check applies before the January 2038 boundary. Dates beyond that boundary are not written to the RTC.

### Automatic time sync

In the 10:01 build, both programs use the "Automatic" toggle. Enabling depends on the saved `clock.automatic` in the panel profile, separately from auto-brightness. If there is no valid profile, initial setup is incomplete, or the toggle is off, the station sends no time requests. A temporarily unavailable network does not stop sensor polling. The original `7f10c278` draft does not have this feature.

1. At startup, Linux loads UTC from the RK816. After connecting to Wi-Fi, the [network service](../src/supervisor/wifi.rs) requests [DHCP option 42](https://www.rfc-editor.org/rfc/rfc2132.html#section-8.3). The private session directory stores the device address and up to 15 distinct private IPv4 server addresses in the order received. The limit keeps the record within 256 bytes. The device's own address is excluded. The service checks that the device address is still assigned. The gateway address by itself says nothing about whether a time server is present.
2. The collector tries the available addresses from the list in order. If there are no addresses or the local attempts fail, and DNS is available, the [client](../src/live/clock/internet.rs) tries `time.cloudflare.com`, `pool.ntp.org`, and the Cloudflare address `162.159.200.123` in turn, on UDP port 123. It moves to the next server after any error except an explicit server refusal. The last address is numeric and works even if names do not resolve. If custom servers are set in the web interface, the panel saves them in a private `time.json` next to the profile. The station then tries only those, without DHCP or the public list, and local network addresses are allowed. For such an attempt, `time_sync_source` is `custom`. This is an outbound request to DNS and time servers. The packets contain no readings, profile, or device identifier. The Qingping cloud and MQTT are not involved. To run without outbound time requests, turn off "Automatic".
3. A temporary thread performs DNS and the [SNTP exchange](../src/live/clock/sntp.rs) with a 900 ms UDP timeout. The collector checks two responses from the same IP address 16–60 s apart. For the next pair, the public server address is resolved again. The tolerance relative to the monotonic interval is 250 ms. After success, the next sync is in one hour. On errors, the backoff increases up to one hour. Plain SNTP does not authenticate the server. Two consistent responses do not guarantee a correct date.
4. The [time check](../src/live/clock/policy.rs) rejects dates earlier than the archive. On a startup without a clock and with existing history, being more than a day ahead of the last record requires a manual check. With a working clock, a divergence of more than 6 s blocks automatic correction. Deviations up to 250 ms are acceptable. Other corrections are limited to 500 ms per response pair. After the last step and two consistent Linux reads, the time is written to the RTC.

In `/health` and `/v1/state`, the `time_sync` flag describes network sync. The values `off`, `checking`, `synced`, `unavailable`, `conflict`, and `failed` are separate from the trustworthiness of measurement dates, `clock_trusted`. If the network is unavailable, a station with a working clock keeps recording history.

Collector `b9247e70` reports two optional fields. For a completed attempt, `time_sync_source` reports `dhcp`, `public`, or `custom`. With `unavailable`, the `time_sync_error` field distinguishes waiting for the network or lease (`network_pending`), a DNS error (`dns`), no usable address (`no_public_ipv4`), a UDP timeout or refusal (`udp_timeout`, `udp_refused`), an invalid reply (`invalid_reply`), a server request to back off (`server_backoff`), a stale sample (`stale_sample`), and local errors (`worker`, `io`). When no value is present, the field is omitted from the snapshot and is `null` in `/health`.

If a retry backoff is still in effect after the network comes back, the collector reports `unavailable` with code `retry_wait`. The panel shows "Will retry sync later." With no network, it shows "Waiting for network," and on an address lookup error it shows "No time server address." With the previous collector, the generic server-unavailable message remains.

If the task that looks up and queries the public server returns no result within 16 seconds, the collector reports `public_timeout`. It no longer uses that result to set the time and waits for the system lookup to finish before the next public request. Polling of sensors and available DHCP servers continues. After a network error, the client picks the next of the current public IPv4 addresses from DNS on the next permitted attempt. Backoffs and the requirement for two replies from the same address remain in place. After a success or a network change, the original DNS order applies again.

After connecting or changing networks, the [client](../src/live/clock/internet.rs) waits 16 s before the first request. It checks the DHCP lease stamp, the order of time server addresses, and the DNS list from `/etc/resolv.conf`. An empty list rules out a public request. The time server from option 42 is available even without DNS. On a network change, an incomplete pair is discarded. A system name lookup that has already started may finish later. Waiting for an old DNS reply does not prevent checking numeric DHCP addresses from the new network. At most one name lookup runs at a time. A stale reply does not change the time or restart the 16 s wait. After losing the network and returning with the same addresses, the countdown starts from the moment of reconnection. If Linux has already accepted a correction, its time is checked as usual, but writing to the hardware clock and confirming sync wait for a check on the new network.

If Linux accepted a correction on a running device but at least one of the two verification reads failed the check, the collector keeps the last confirmed reference point. A possible error within the archive's normal 6-second tolerance also blocks writes. Resuming requires two consistent readings within 250 ms of the previous or requested time, accounting for the elapsed interval. A repeated network correction goes through the same check. Restoring the clock's progression does not by itself confirm sync with a server and does not trigger an RTC write.

If replies from a single local time server disagree, its pair is discarded. After 16 s, the collector checks the next address from DHCP. After the last address, it may contact a public server if DNS is available, even if DHCP provided only one address. Each new source requires two consistent replies of its own. Without DNS, the collector waits for an available local address. After a successful sync, the next hourly cycle starts again with local addresses.

On a write error in Linux or RK816, the collector waits before retrying. A write error by itself does not trigger a request to the fallback server.

Failure backoffs are tracked per DHCP time server address or per DNS list for the public service. On returning to a previous network, the remaining backoff is kept. An explicit SNTP reply telling the client to stop requests blocks the corresponding local server or public service for an hour. A port-unreachable error is handled as an ordinary network failure.

[Mac tests](../src/live/clock/internet/tests.rs) cover a DNS change A → B → A, a partial file during an update, a late reply from the old network, iterating through 15 addresses before the public service, switching to a second local server without DNS, a change in address order, return after a refusal, and reuse of an address within a single pair. [The temporary SQLite test](../src/live/clock/recovery.rs) changes the lease with the same DNS between setting and rereading the time. Also tested are a frozen initial date, manual and network recovery, and rejection of an incorrect 6-second offset on either the first or second read. System and hardware clocks are simulated.

On the CGS1 on December 16, after booting at 10:01, the date was deemed valid. DHCP populated `clock.lease`, and `clock.dhcp` had no usable address. In a separate check on the device, DNS returned four public IPv4 addresses for `time.google.com`. In observations through 10:15, the status remained `unavailable`. The clock being close to the Mac's does not confirm a successful network sync. The cause of the unavailability needs to be checked separately.

On the Mac, we tested exchange with a local UDP server, mocked DHCP replies, source switching, clock errors, and confirmation through a temporary SQLite. During Mac sleep, the interval by the system clock was 966 s longer than the process run interval. The client rejected that pair and accepted consistent replies after wake. Mac DNS returned the address `198.18.0.111` for the public server, which the filter excluded. At the time of this check, a public server reply on the CGS1 had not yet been confirmed.

During two panel swaps at 10:56 and 10:59, the USB log showed `off` and then `checking` with `clock_trusted=true` continuous. During `panel.stop`, the collector [cancels network correction](../src/live/clock/recovery.rs). In the installed version `f3b88f92`, after the panel returned, waiting for a permitted retry could appear as an ongoing check. The Mac reproduction covers both temporary unavailability and the hour-long ban on a repeated request. The cause of the initial network failure cannot be determined from this version.

### Network time check on the CGS1

On December 16 at 12:42 and 12:44 MSK, `clock_trusted=true` and `time_sync=synced` were obtained on `f3b88f92`. Wi-Fi was working, the DHCP lease was confirmed, and no usable local time server was present. On each read, the UTC seconds of Linux and RK816 matched. The installed collector does not report the source address or type. A `synced` status by itself does not prove an RTC write. With a deviation of up to 250 ms, the [correction rules](../src/live/clock/policy.rs) allow a successful sync without adjusting the clock.

In a separate check on the CGS1, a program run from tmpfs used the collector's [public IPv4 selection](../src/live/clock/internet.rs) and [SNTP parsing](../src/live/clock/sntp.rs). Two replies were received from the same `time.google.com` address 16,050 ms apart. Round-trip times were 62 and 48 ms, and Linux lagged the estimates by 46 and 40 ms. The time from the second reply lagged the calculation based on the first reply and the monotonic clock by 7 ms. Both samples passed the check. The program did not change the clock, and the poll counter grew from 4888 to 4897 in the same session. The temporary file was deleted.

At 12:45, seven rows of both periods and 77 SQLite quarter-hours were reconciled. The first 70 points matched the export saved on the Mac at 11:00, and seven more were added at 15-minute intervals. The maximum sample age was 1336 ms. The check does not cover RK816 retention through a full power loss.

When panel `e451ba1c` was replaced with `33f81f1c` at 12:45, the collector again went through `off`, `checking`, and `synced`. In build `b9247e70`, the [time client](../src/live/clock/recovery.rs) keeps a completed sync and the next attempt deadline if only the panel changes while the lease, time servers, and DNS stay the same. During `panel.stop`, new requests and clock writes are blocked. An incomplete pair is canceled. Network loss, a lease change, and disabling automation cancel the previous confirmation. This was tested in simulation on the Mac.

After installing `b9247e70` on December 16, the device reported source `public` with error `udp_timeout`. After the panel changed from `ec49cd86` to `796d761e`, a `retry_wait` backoff appears in cycles 658 and 741. At 20:48 MSK in cycle 3534, the public source timed out again. At that point `clock_trusted=true`, the RK816 clock matched Linux, and 109 SQLite points through 20:45 were verified. Keeping a successful `synced` status across a panel change has not yet been verified on the device.

At 23:40 MSK on build `2bc72504`, the DHCP lease was active, and the session had no list of local time servers. For the check, a separate ARM program with the same address selection and SNTP request functions was run from `/tmp`. DNS returned four public IPv4 addresses for `time.google.com`. Each was tried once with a 17 s pause between attempts. None of the addresses replied within 900 ms. This reproduces `udp_timeout` outside the collector but does not establish why replies are lost. The API still showed `clock_trusted=true`. The program did not change the clock and was deleted after the check.

On December 17, the same check on the CGS1 established the cause. From the home network, `time.google.com` addresses do not respond on UDP 123, so this server was removed from the list, while `time.cloudflare.com`, `162.159.200.1`, `162.159.200.123`, `pool.ntp.org`, `time.windows.com`, and `ntp1.vniiftri.ru` replied within 10–55 ms. The router's DNS was working at the time. Addresses 1.1.1.1 and 8.8.8.8 do not serve NTP. Over 8.5 hours without sync, the Linux system time drifted about 2 s ahead of the Mac, while RK816 stayed within a second. For this reason, the collector now tries several servers in turn.

## Startup procedure

From `station` on a Mac with [cross-compilation](../README.md) set up and a CGS1 connected

```sh
sh scripts/arm-cargo.sh build --release --locked --offline
```

The collector is installed only as part of a pair through [standalone launch](APPLIANCE.md#updating-the-collector-and-panel-together). The separate `install-station.sh` script has been removed. It wrote to the old path `/data/.local-air/local-air` and left `/tmp/air-install.*` on error. Copying into `appliance/` bypassing the manifest would break the pair check. The [pair installer](../../tools/appliance/src/usb.rs) runs `--setup-station`. On first launch, Rust checks the sensor type and migrates a usable TVOC baseline with its date and a fresh heating estimate into its own database. Passwords, accounts, and cloud queues are not migrated to the database. Reinstalling keeps the history and already recorded state.

On a dedicated system where the UART and sensors are free, the entry point is `/data/.local-air/appliance/air-service --station`. Before launch, `/data`, `/proc`, and `/sys` must be mounted, the clock set, and drivers available. The process checks the time and waits up to 30 s for the board to be ready. It does not need ADB, SnowApp, internet access, or Home Assistant. It does not stop other processes. If the stock watchdog or SnowApp is running, another process holds a descriptor, or ttyS0 is locked, it refuses to initialize. A second instance is blocked. Autostart binding is disabled at this stage.

For a session with port handoff and automatic return on a production device

```sh
sh scripts/dev/run-co2-trial.sh stall
sh scripts/dev/run-co2-trial.sh station 750
```

**The second command interrupts the interface for the duration of the test.** 60–3600 seconds are allowed. The `station` variant uses the installed program and [secure port handoff](LIVE.md#direct-s8-check-and-automatic-rollback). The script restarts initialization. During the test, power comes from the adapter, the supervisor process is paused, and network services keep running. A separate timer watches the log. If the process hangs, it terminates the test process and resumes the watchdog. After the return, SnowApp performs its own TVOC preparation again. Reinitializing a warmed-up board does not prove startup from a full power removal.

For [Linux boot probing](BOOT.md), the `--station --duration 120` variant was added to the source code. The duration of 60–3600 s is set before the network parameters. At the end of the session, the service releases the port and saves the last checkpoint. The probe uses a separate build and runs before the stock watchdog.

## Graceful shutdown and history preservation

The new build includes a [local protocol](../src/supervisor/shutdown.rs) for future standalone startup. It works only for `--station` without a time limit and `--supervise`, when the external launcher has explicitly passed the `LOCAL_AIR_SHUTDOWN_DIR` variable. A normal start without this variable keeps the previous behavior. Time-limited probes and port handoff sessions ignore it. Autostart on the CGS1 is unchanged.

1. The launcher uses `mktemp -d /tmp/air-station.XXXXXX` to create a new directory in RAM owned by root with permissions 0700. It passes the absolute path in `LOCAL_AIR_SHUTDOWN_DIR` and reports the same directory to the display. Files in this directory are handled with `umask 077`.
2. After the first cycle, the station clears old requests and publishes `shutdown.token`. This is the UUID of the current launch attempt in lowercase followed by a single LF character, 37 bytes in total. The launcher waits for the token before starting the display. When the child service restarts, the supervisor issues a new UUID. The launcher remembers the current session ID and updates it when the attempt changes.
3. After explicit confirmation, the display saves its settings, writes an exact copy of the current token to a new regular file with permissions 0600, and atomically publishes it as `shutdown.request`. The [display](../../panel/src/app/system.rs) creates a hard link and immediately removes the temporary name. The protocol accepts only a file with a single remaining name. Symbolic links, partial writes, and foreign IDs are rejected.
4. Before the next cycle, the service picks up the request, releases the UART, saves the last sample and the heat correction, checks `PRAGMA integrity_check`, and closes SQLite. This also applies during warm-up. Saving does not create an artificial quarter-hour.
5. A standalone `--station` publishes `shutdown.ready`. Under supervision, the child service writes `shutdown.done` instead. Only after the child exits successfully and the UUID is verified does the parent rename the file to `shutdown.ready` and exit without restarting. If the child service fails, the previous restart rule applies.
6. The launcher waits for exit code 0 and for the contents of `shutdown.ready` to match the remembered token. If either confirmation is missing, the device must not be powered off. Power and file system sync decisions remain with the external program. The station and the supervisor never invoke shutdown or reboot commands themselves.

In development mode, the [port handoff script](../scripts/dev/co2-trial.sh) issues `shutdown.token` only on a fresh `dev` launch. Reloading only the display does not replace the running script. It accepts the same `shutdown.request`, requests a normal save through `dev.stop`, waits for both processes to exit, and checks SQLite. After `sync`, with `Full` or `Charging` it requests charging mode through `reboot charge`, and with `Discharging` it calls `poweroff` through init. On error, it falls back to SnowApp. The regular `sh scripts/dev/dev.sh stop` command does not request a shutdown.

On a Mac, the protocol and SQLite failures are tested with the `cargo test --release --offline --locked --lib` command. The `sh ../tools/run.sh check-shutdown` command tests the script branches with mocked system commands. These tests do not require a connected device. Physical power-off and the transition to charging mode have not been tested yet.

## Battery test

A regular development session requires external power. Reloading the display with `reload` keeps the existing collector and launch conditions. The separate `sh scripts/dev/dev.sh start-battery` command is meant for a new session while SnowApp is running. It refuses to start on top of an active session. The probe requires a connected adapter, a healthy battery charged above 30%, PM2.5 turned off, and `autosleep=off`. Before handing off the sensors, the [script](../scripts/dev/co2-trial.sh) runs the `air-service --battery-check` check. In this mode, it does not grant permission to control PM2.5 or power off.

The [collector](../src/live/battery.rs) and an independent watchdog allow one discharge period of up to 600 seconds. The countdown starts when `Discharging` is detected. The collector saves a checkpoint when switching to battery, then once a minute, and when the adapter is reconnected. If power returns in time, operation continues. A second disconnect, reaching the limit, a charge of 30% or lower, or a monitoring error triggers shutdown and a return to SnowApp. The watchdog gives the collector up to 12 seconds to finish after a stop request.

After USB is connected, the `sh scripts/dev/dev.sh report /tmp/air-dev.XXXXXX` command reads the log even from a finished session. Substitute the path printed at startup. The directory in `/tmp` remains available until reboot. `return_display` records the state of the active buffer, the fb0 mode, backlight, and power. The physical response of the display requires a separate check.

On a computer, the scripts are tested with the `sh ../tools/run.sh check-battery` and `sh ../tools/run.sh check-display-return` commands. On December 15, 2026, USB was disconnected from the CGS1 for 95 seconds. The watchdog recorded discharge for 92.64 s. The charge changed from 98% to 97%. The collector recorded 46 cycles with 46 valid values each for CO₂, temperature, and humidity. TVOC was warming up, and PM2.5 was turned off. The owner confirmed that the charging indicator disappeared and that swipes worked. After USB was reconnected, the processes kept their PIDs, `battery=returned`, `charge=true`, the checkpoint was saved, and SQLite returned `integrity=ok`. This was a test with a working battery. A complete power removal was not tested.

During the previous graceful return, SnowApp acquired the UART and input before the first frame. 5.2 s after the watchdog returned, DRM still had no buffer. At the next check after 17 s, the mode was 720 × 720, the descriptors were changing, and the owner confirmed swipe response. The script now repeats the check for up to 12 s after the ports are ready. The repeated checks were tested in simulation.

## Sensors

1. [Initialization](../src/live/station.rs) checks the profile, the names of both I²C drivers, the power nodes, ttyS0, and port ownership. On the tested board, writing `1` is used for the shared line `pwm-sensor.27/enable` and for CO₂ `pwm-co2.29/enable`. The 100 ms delays were chosen for the probe. PM2.5 has a separate worker thread controlled from the menu. S8 initialization does not perform a hardware reset or calibration.
2. For TVOC, `iaq_init` is executed. The baseline must consist of eight hexadecimal digits, be neither zero nor all ones, and be less than seven days old. After it is written to `iaq_baseline`, the result is read back. If it matches, a minimum of 720 s applies. If there is no valid baseline or it does not match, the [first check](LIFECYCLE.md#channel-preparation) occurs after 4 hours. If the driver fails, the channel stays in the `initializing` state with zero remaining time until the next attempt an hour later. Displaying a value requires an accepted baseline and a successful probe. Without a confirmed date, readings are available locally, and after the time is restored the service reads the baseline again for storage. After that, the service updates it once an hour. A failure of a subsequent save does not hide ready readings. Full initialization with a retry was tested on a Mac with a mocked driver.
3. Temperature and humidity are computed together. If the saved estimate is less than 1800 s old, the first valid probe triggers a [heating recalculation](LIFECYCLE.md#heating-correction-on-restart). Otherwise, the model starts from zero. Readiness requires 20 consecutive pairs. The Wi-Fi state is used as an input to the heat correction, and a missing wlan0 does not prevent collection.
4. The S8 is polled through ttyS0. The module checks the response length, status code, and CRC. The cycle start is scheduled by the monotonic clock every two seconds. In normal mode, channel errors leave its value empty, and other measurements continue.

During warm-up, the `sensors.tvoc` object in the `GET /v1/state` response contains the full duration `startup_ms` and the remaining time `remaining_ms` in milliseconds. The period is counted from sensor startup. In `initializing` with zero remaining time, the [panel](../../panel/README.md#tvoc-warm-up-in-settings) shows that it is waiting for baseline confirmation. Readiness is indicated by the `collecting` status. After warm-up or when the data is stale, the `startup_ms` field is absent.

### Compensation check on the device

On December 16, after a reboot at 18:50 MSK, collector `b9247e70` reported in `/health` a restored heat correction age of 332 s. For cycles 166–169, absolute humidity was recalculated from the temperature and relative humidity of the previous cycle in `/v1/state`. All four values (6195, 6213, 6231, and 6248 mg/m³) matched `compensation.humidity_mg_m3`. The `written` status confirms that the driver accepted the command. The sysfs node is write-only.

On the screensaver, in cycles 1243–1325 of collector `b9247e70`, `actual_brightness` was 20. The filter accounts for an offset of 10 and gets a target backlight contribution of 1.1 × 30 / 1000 = 0.033 °C. The contribution decreased from 0.104203 to 0.099943 °C. For 82 consecutive steps, the filter components were independently recalculated from sysfs values and compared with `compensation.heat` in `/health`. All steps matched to within 10⁻¹² °C.

When blanked manually, the display stayed in the `Off` state for 27.806 s. In two consecutive probes, 1344 and 1345, the driver level was 5. The target correction became zero, and the accumulated correction decreased from 0.098937 to 0.098883 °C. After waking at level 20, the target returned to 0.033 °C. From probe 1348 to 1426, the accumulated correction decreased from 0.098726 to 0.094674 °C. In the stable intervals, all 79 calculation steps matched `/health` to within 10⁻¹² °C, and the humidity transfer status remained `written`. During transitions 1345–1348, the sysfs read and the state publication could refer to different moments, so they were excluded from the comparison. The [filter test](../tests/environment.rs) uses the recorded initial values in each of the two modes.

On December 16, on collector `f3b88f92`, five sequences of opening, modifying, and closing `absolute_humidity` were observed over five TVOC cycles. The node is write-only. This observation confirms the sysfs write but does not allow reading the value or assessing the effect inside the sensor.

When the LCD was turned off on USB power, the backlight dropped from 766 to 5 for about 190 s. 88 consecutive pairs of raw and corrected readings for cycles 2050–2137 were saved. On a Mac, the [filter](../src/sensors/trh.rs) was run from the 11:00 state. Before observation began, power, Wi-Fi, and a backlight of 766 were assumed unchanged. Placeholders were used for the missing raw temperatures before cycle 2050, and they fully left the window before the comparison. With the turn-off starting at cycle 2040, all 69 full windows matched the CGS1 readings to within 0.1 °C and 0.1 percentage points of humidity. With the turn-off shifted by one cycle, 68 of 69 pairs matched. Without accounting for the turn-off, 25 temperatures and 7 humidity values matched. This is a check of calculation reproducibility. The observation was interrupted before the next checkpoint, and the final coefficients in the database were not verified.

The next build of the [collector](../src/live/feed.rs) passes the `compensation` field in `GET /health`. It exposes the `heat` coefficients, the restored state age `heat_restored_after_s`, the humidity write status `humidity_status`, the value being sent `humidity_mg_m3`, and the accumulated errors `humidity_failures`. When the snapshot is stale, diagnostics are unavailable. The [USB log](APPLIANCE.md#development-log) prints changes in statuses and error counts. The installed `f3b88f92` does not have these fields yet.

When a thermal correction is imported, the original POWEROFF_TIME is preserved. From then on, the age is determined by the last successfully accepted temperature and humidity pair. If a climate read fails, ending the session does not extend the validity of the old estimate. Each coefficient is checked against the −10 to +10 °C range, which matches the import limit. Tests cover the 1799 and 1800 second boundaries, a future timestamp, a corrupted record, and a restart after a read failure. If the cycle or the PM2.5 shutdown fails, the collector attempts to save already accepted data without confirming power-off.

SQLite copies before and after the reboot show a single TVOC baseline save time, 22:01:04. The heating estimate timestamps changed from 22:00:00 to 22:11:40, then to 22:15:00 and 22:30:00. After an hour of running the installed collector, the baseline timestamp updated to 23:11:02 MSK. At 23:11:15, the check reported `valid` with an age of 13 s. Both history windows for the five channels matched the 22 quarter-hour intervals in SQLite, accounting for gaps. This observation applies to the previous version. Tests of the next version on the Mac use a temporary database and mock driver files.

## History

The [archive](../src/history/archive.rs) uses Unix time in milliseconds. Transactions run with `synchronous=FULL`. The `readings` table stores the nearest valid cycle at or before the quarter-hour boundary and separate checkpoint records. A previous cycle counts only if it was no more than 6 s before the boundary, and a following cycle only if it was no later than 6 s after it. Missed intervals are not backfilled. Unreliable clocks or clocks running backward cause the write to be rejected.

- `quarters` contains only quarter-hours. `slot_ms` sets the boundary, and `observed_ms` is the actual time of the selected cycle.
- `daily` computes minimums, maximums, and value counts from quarters, skipping empty channels.
- `is_quarter=0` marks an interim save when the filter fills or the session ends. One such record is stored per interval. It does not affect daily extremes.
- `state` stores the profile, heating parameters, and TVOC baseline. Old readings are deleted on the next write according to the [retention limit](#local-dates-on-charts). On a sudden power loss, the not-yet-written part of the current interval may be lost.

The [diagnostic recording](RECORDING.md) still saves detailed cycles to `/tmp` and copies them to the Mac. When the archive is installed, final values from `record` mode also go through the persistent history rules. Monitoring and simulation modes do not write to `LAH1`.

### Corrections at measurement time

At the start of autonomous polling, the [collector](../src/live/direct.rs) reads the [saved profile](../src/live/profile.rs) before obtaining a timestamp and accessing the sensors. This snapshot is used to check automatic clock adjustment and to select corrections. Before network time sync is applied, the permission is checked again. If the panel replaced the profile between opening and checking the file and the old file has already been deleted, the collector opens the new file once and rechecks its permissions. If the file is missing or the permission, version, or correction checks fail, the original measurement is kept.

The [common profile reading rules](../../crates/air-offsets/src/profile.rs) apply to the standalone panel and to history recording. The file must be a regular file owned by the settings directory owner, with `0600` permissions, a single hard link, and a size up to 16 KiB. The device checks the version, the required brightness, screensaver, and night mode fields, delay ranges, manual time offset, and the corrections themselves. A fragment with only a version and a corrections array is not enough. Fields for new displays may be omitted. If the panel does not recognize, for example, the language of a newer build, it keeps the profile read-only and uses the same validated corrections as the history. PM2.5 selection and clock sync permission are checked separately.

Corrections from the snapshot are used for samples in the last 6 seconds before a quarter-hour and exactly at the boundary. If the boundary was crossed between two polls, the correction of the previous sample is stored. A change saved while waiting for a CO₂ response takes effect from the next poll. On the Mac, a correction change from +10 to −20 ppm was tested. After reopening SQLite, for two raw samples of 800 ppm each, the daily chart shows 810 and 780 ppm, and the monthly chart shows a minimum of 780 and a maximum of 810 ppm. The indexes remained unchanged.

The `display_changes` table stores only changed values in original units. The key is `slot_ms`, and `observed_ms` must also match on read. All three tables are updated and purged in a single transaction. Old LAH1 databases open without recalculating history. Checkpoint records and quarters without changes have no additional row. Daily display minimums and maximums are computed after the corrections of individual quarters. POA and PMV are calculated from the original synchronous measurements.

- For the panel, `/v1/state` reports `history_display=true`. The `GET /v1/history/display/24h` and `GET /v1/history/display/30d` responses contain `offsets_applied=true`. Calendar parameters are [the same](#local-dates-on-charts).
- Raw data is available through `GET /v1/history/24h` and `GET /v1/history/30d`. Manual corrections do not change `/v1/state`, MQTT, heating parameters, or calibration.

On the Mac, 32 days of synthetic readings for five channels were written to a separate database with alternating corrections and a checkpoint record for each interval. After closing and reopening, 2976 quarter-hour intervals for 31 days remained, along with the same number of checkpoint records and 2976 correction rows. The file size is 756 KiB. Both periods, raw and display values, and index matching were verified. The [archive tests](../src/history/archive/tests/display.rs) separately check compatibility, transaction rollback, and missing measurements.

## Comparison with SnowApp history

The [comparison program](../examples/compare-archive.rs) opens a local consistent copy of `Snow.db` read-only, transfers 15-minute points for four channels into a separate temporary SQLite database, and checks reopening, values, time slots, and the last day's extremes. This check does not modify the device history. It verifies that the same data is stored. An independent comparison of calculations on a shared input sample is described in the [14:30 report](LIVE.md).

```sh
cargo run --offline --locked --example compare-archive -- "$copy/Snow.db"
```

In the copy from December 15, 2026, up to 15:00 MSK, 384 values were read. In the window of the last 96 quarter-hour intervals, the 02:15 point was missing. The December 14 23:45:01 record was matched to 23:45:00 only in the comparison. The one-second shift is explicitly shown in the report. All 384 values were preserved unchanged.

| Channel | Points for December 15 up to 15:00 | Minimum | Maximum | Comparison with daily table |
|---|---:|---:|---:|---|
| CO₂, ppm | 60 | 401 | 1043 | Matched |
| Temperature, °C | 60 | 15.4 | 26.5 | Matched |
| Humidity, % | 60 | 24.1 | 39.7 | Matched |
| TVOC, ppb | 60 | 279.428 | 1251.815 | Matched |

In the original December 14 backup, for 00:00–00:45, the daily temperature row has a minimum of 25.1 °C, while the four history values are 25.1, 25.1, 25.0, and 25.0 °C. The service computes a minimum of 25.0 °C. The cause of the discrepancy inside SnowApp has not been determined. No discrepancies were found in the other three channels.

## On-device test, December 15, 2026

From 15:06:14 to 15:18:45 MSK, after initialization, the custom service ran 375 cycles at 1998–2002 ms intervals. There were no read errors. It obtained 375 ready CO₂ values, 356 each for temperature and humidity, and 15 for TVOC. The driver confirmed the baseline. The first TVOC result, 290.65 ppb, became available on cycle 361, after 720 s. The other channels worked throughout the warm-up.

| Actual time, MSK | Type | CO₂, ppm | °C | Humidity, % | TVOC, ppb |
|---|---|---:|---:|---:|---:|
| 15:06:52.922 | First filter fill | 867 | 23.1 | 33.4 | Warming up |
| 15:14:58.922 | Quarter 15:15 | 828 | 22.9 | 33.4 | Warming up |
| 15:18:42.922 | End of test | 850 | 23.0 | 33.2 | 291.479 |

The first and last measurements in the table are checkpoints. The daily window and extremes include only the 15:15 point. A gap appeared in the SnowApp history database at that moment. After the installed program was restored, UART, touch input, network, the HA process, startup checksums, and the integrity of both databases were verified. SnowApp restarted TVOC warm-up for 720 s.

After the test, the executable was updated with history window reading and waiting for drivers at startup. The database SHA-256 was unchanged. History window reading, failure on a busy port, and 81 tests on the Mac and CGS1 were verified. The startup path before SnowApp after a power-off was not exercised. A hang with a real stopped app was intentionally not triggered.
