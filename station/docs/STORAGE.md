# Simulator history and settings

[Persistent history on the CGS1](STATION.md) is stored on the `/data` partition in the SQLite database `LAH1`. Timestamps in this database come from the device.

[Detailed diagnostic recording](RECORDING.md) uses a separate database with the `capture`, `observations`, and `faults` tables. Timestamps there come from the device clock. The database with virtual time is described below.

[air-service](../README.md) uses its own SQLite database. Without `--db`, data lives in memory until the process exits. To persist it, specify a separate file in a writable directory. Run commands from `Qingping CGS1/station`.

## Quick start

```sh
cargo build --release --locked --offline
../target/release/air-service --simulate --db demo.sqlite3 --scenario day --pm25-off --at-ms 86400000
../target/release/air-service --simulate --db demo.sqlite3 --history 24h
../target/release/air-service --simulate --db demo.sqlite3 --history 30d
../target/release/air-service --simulate --db demo.sqlite3 --speed 120
```

The first simulator command fills one day and prints the current snapshot. The next two read the history. The last one starts the service with the saved scenario and PM2.5 state. At ×120 speed, each new quarter hour arrives every 7.5 real seconds. Ctrl+C stops the process. Points already written remain in the file.

### Data for QML

GET only, on `127.0.0.1`. Every data response is tagged with `simulated: true` and `version: 1`.

| Path | Contents |
|---|---|
| `/v1/state` | [Current readings, states, and age](SIMULATION.md) |
| `/v1/settings` | `settings.scenario`, `settings.pm25_enabled`, and `settings.speed` of the current run |
| `/v1/history/24h` | `sensors` holds five arrays of 96 values each. Each value is a number in channel units or `null` |
| `/v1/history/30d` | Five arrays of 30 days each. A day with data is an `{"min": …, "max": …}` object, a day without data is `null` |
| `/health` | `status` is `ok` or `degraded`. `history_pending` indicates whether there are unwritten points |

The channel keys are `co2`, `pm25`, `temperature`, `humidity`, and `tvoc`. Time is in milliseconds since the start of the scenario. `now_ms` sets the sampling moment. `end_ms` is the start of the last interval, and `step_ms` is the interval length. The oldest points are on the left. The time of the element at index `i` is `end_ms - (length - 1 - i) × step_ms`. Before the simulation starts, all positions are empty. Gaps are not replaced with zeros. The current day may be incomplete.

In the new build, the snapshot and both windows also contain `indices`. In the snapshot, these are two integer values, `pmv` and `poa`, each of which can be `null`. In the history, these are two arrays with the same bounds and slot shape as the physical channels. [The calculation order and verification](MATRIX.md#verifying-the-indices-in-the-local-app) are shared by the simulator and the station. For 2879 quarter hours in the warm scenario, both full HTTP windows and navigation across seven charts were verified. The responses, including headers, took 8447 and 8371 bytes, respectively.

## Recording rules

- The [Recorder](../src/simulation/storage.rs) processes every boundary crossed, even if time jumps ahead by a full day at once. The first snapshot is at 900,000 ms. The `quarters` table has one row per pair of scenario and virtual timestamp. Five corrected readings are written. Disabled state, warm-up, staleness, failure, invalid numbers, and code 99999 produce SQL NULL.
- Daily minimums and maximums are computed from quarter hours. A virtual day starts at zero and lasts 86,400,000 ms. A point on the day boundary opens the next day. Binding to the RTC, the real date, and the time zone is yet to be implemented.
- When the service starts, the simulation is restored by deterministic replay up to the last saved quarter hour of the selected scenario. The incomplete interval and downtime are not counted. The longer the history, the longer startup takes. `--at-ms` sets an absolute mark of up to 30 days inclusive. Previously written rows are kept on replay and when time is moved backward, and a query before the past mark hides future rows.
- The `--scenario`, `--pm25-off`, `--pm25-on`, and `--speed` settings override only the corresponding fields in `preferences`. Without a file, the defaults are `warm`, virtual PM2.5 enabled, and ×1. The `--history` command without `--at-ms` does not change the settings. The port, duration, and one-time mark are not saved. Changes take effect at startup. For independent experiments with different settings of the same scenario, use separate files.
- Read windows are limited to 24 hours and 30 days. Old rows are not deleted automatically. If a write fails, the transaction is rolled back. The service keeps polling, holds unconfirmed snapshots in memory, and retries after five real seconds. On exit with `--duration`, a final attempt is made. A crash loses the unconfirmed queue.
- The file stores the `LAIR` identifier and schema version 1. The name `Snow.db` is forbidden. Files from other applications, links in place of a file, and unknown schema versions are rejected. Initialization is possible in a new or empty file. The stock database and Qingping configuration are not required.

## Verification

```sh
cargo test --locked --offline storage
QMLTESTRUNNER=/opt/homebrew/opt/qt@5/bin/qmltestrunner sh scripts/checks/check-qml.sh
../target/release/air-service --simulate --db month.sqlite3 --scenario day --pm25-off --at-ms 2592000000 --history 30d
sqlite3 -readonly month.sqlite3 'PRAGMA quick_check; SELECT count(*), count(pm25), count(tvoc) FROM quarters;'
```

On December 15, 2026, a Mac run over 30 virtual days produced 2880 rows, 0 PM2.5 readings, and 2865 TVOC readings. The integrity check returned `ok`. The file took 136 KiB. On the CGS1, a restart with a separate database in `/tmp` over one virtual day was verified, along with reading settings and history over HTTP. The file took 12 KiB. After verification, the temporary files on the device were deleted.

[Tests](../tests/service/storage.rs) cover reopening, duplicates, early queries, PM2.5 toggling, transaction failure, a busy database, the day boundary, and scenario isolation. A separate test limits the number of in-memory SQLite pages, gets `SQLITE_FULL`, and retries writing 192 rows after the limit is lifted. No physical storage is filled to simulate running out of space.
