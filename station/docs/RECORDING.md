# Directly polling four CGS1 metrics

For persistent history and hardware initialization, use [station mode](STATION.md). The following describes diagnostics with sensors that are already powered.

The [Rust collector](../src/live/direct.rs) reads CO₂ through the Senseair S8 on `/dev/ttyS0`, temperature and humidity from `3-0044/temper_humidy`, and TVOC from `3-0058/iaq_measure`. The `co2_eq` field from TVOC is not used. This mode has no SnowApp tracing, simulator, HTTP, or MQTT publishing. PM2.5 stays off.

## Running

From `station` on a Mac with the device connected over USB and the ARM build configured

```sh
sh scripts/arm-cargo.sh build --release --offline --locked
sh scripts/dev/run-co2-trial.sh stall
sh scripts/dev/run-co2-trial.sh record 180
```

The first `stall` check works with test processes. **The `record` command temporarily stops SnowApp, the UI, and stock network supervision.** If `SIGTERM` fails, a forced exit may occur after the database checks, as in the [S8 check](LIVE.md#direct-s8-check-and-automatic-rollback). During the experiment, the stock history may miss a quarter hour. After the handback, a new TVOC warm-up may start. The script does not change autostart, drivers, or firmware settings.

This build allows 60 to 3600 seconds. The limit applies to a test with temporary port handover. The script assumes powered sensors, stock TVOC warm-up with `prepare_duration=720`, and SnowApp running for more than 750 s. The initial heating compensation state comes from a recent `temp_fix.ini`. The state data and filter assumptions are described in [observation mode](LIVE.md). Process age alone does not confirm successful TVOC calibration. A cold start requires separate sensor initialization.

## Storage

The [on-device script](../scripts/dev/co2-trial.sh) hands control to the single Rust process that has the port open. The timer and recording run on the CGS1 independently of the Mac. Each cycle start is scheduled on a monotonic clock with a 2 s step. Overdue cycles are skipped without a burst of catch-up requests. The S8 response timeout is capped at 1200 ms. The system time for all readings in a cycle matches the poll start, in Unix milliseconds by the CGS1 clock.

Data is written to a new SQLite `samples.sqlite3` in a private temporary directory on the device. It uses the `LOBS` format for real measurements, separate from the `LAIR` simulation and the factory `Snow.db`. Each cycle is committed in one transaction. If a channel fails, its value is absent and the other readings are saved.

| Table | Contents |
|---|---|
| `capture` | Source `direct`, start and end time, requested duration in seconds, and period in milliseconds. Until completion, `finished_ms` is NULL |
| `observations` | Time `at_ms`, channel `sensor`, raw value `raw`, processed result `value`, unit `unit`, readiness `ready` |
| `faults` | Time, error source, and cause. The shared temperature and humidity sensor is named `climate` |

For temperature and humidity, the first 19 pairs are saved with `ready=0`. After a gap of more than three seconds or an SHT3x error, 20 consecutive pairs are required again. For CO₂ and TVOC, successfully decoded responses count. A database error, the clock going backward, loss of external power, or six consecutive errors from one source ends the capture. A separate timer monitors log growth after transactions. If there is no progress for about 10 s or the duration limit plus 12 s is reached, it kills the hung process and resumes supervision. Restarting the UI takes additional time.

The [Mac script](../scripts/dev/run-co2-trial.sh) prints the `recordings/<timestamp>.<suffix>` path and saves the log, the on-device path, and the database there. Before deleting the copy from the device, it verifies SHA-256, `integrity_check`, recording completion, the presence of ready values for all four channels, and a successful handback. For a report on [ready measurements](../scripts/recording/report-recording.sql), run

```sh
sqlite3 -readonly "$capture/samples.sqlite3" < scripts/recording/report-recording.sql
```

Here `capture` is the path to a specific run's directory. If USB is disconnected for a long time, the data stays in the device's `/tmp` until reboot. After the connection is restored, check `trial.log` and `exit-code` at the path from `device-path` and move the database off the device before power is cut. If there is a SQLite journal file, save it together with the database for recovery on the copy.

## Result from December 15, 2026

From 14:54:26 to 14:57:26 MSK, Rust recorded all 90 cycles in 180.079 s. The spacing between adjacent timestamps was 1999–2002 ms. The database has 360 measurement rows and zero errors. The statistics are based on ready readings.

| Channel | Ready out of 90 | Minimum | Mean | Maximum |
|---|---:|---:|---:|---:|
| CO₂, ppm | 90 | 857 | 859,4 | 862 |
| Temperature, °C | 71 | 22.9 | 22.949 | 23.0 |
| Humidity, % | 71 | 33.2 | 33.461 | 33.8 |
| TVOC, ppb | 90 | 279,714 | 286,391 | 292,575 |

During recording, the Rust process held `/dev/ttyS0` and its SQLite open. Verified copies of both databases passed `integrity_check`. The checksum of the transferred SQLite matched, size 32 KiB. Separate rehearsals with an error and a recording stop on test processes ended with control being handed back.

After Rust finished, the stock watchdog started SnowApp. The return of ttyS0 and touch input, CO₂ updates, and the Wi-Fi connection were verified. The HA service kept its PID. PM2.5 stayed off. The stock TVOC accepted the saved baseline and started a 720 s preparation. Checksums of the autostart and app files were unchanged. Operation over an hour, a day, and after a cold start was not tested in this run.
