# air-service for Qingping CGS1

A Rust service and library for firmware 4.1.8_0287. The [s8](src/sensors/s8.rs) and [pm25](src/sensors/pm25.rs) modules parse frames, [scd30](src/sensors/scd30.rs) parses the text values of the SCD30 driver, and [uart](src/sensors/uart.rs) manages the exchange. The [trh](src/sensors/trh.rs) and [tvoc](src/sensors/tvoc.rs) modules read values from sysfs and reproduce the firmware calculations. In simulation mode, the service takes data from recordings and serves it through a local HTTP API. The production device runs in [standalone mode](docs/APPLIANCE.md). Linux runs Rust and egui, and the original programs remain available for rollback.

## Where to find the code

| Task | Files |
| --- | --- |
| Parse sensor frames or check UART | [Sensors and protocols](src/sensors/) |
| Change shared readings, sensor states, or freshness rules | [Measurement model](src/model.rs) |
| Check polling and initialization on the CGS1 | [Working with hardware](src/live/), [channel states](src/lifecycle.rs) |
| Change history recording and chart sampling | [Device archive](src/history/archive.rs), [history windows](src/history/mod.rs), [offsets](../crates/air-offsets/src/lib.rs) |
| Replay readings without a device | [Scenarios](src/simulation/), [simulator database](src/simulation/storage.rs) |
| Change HTTP, MQTT, or Discovery | [Server](src/server/), [publishing](src/mqtt/) |
| Check startup and recovery | [Process supervision](src/supervisor/), [device control](scripts/appliance/) |

Commands from the [documentation](docs/) run from the `station` directory unless another directory is specified explicitly. [examples](examples/) contains examples for `cargo run --example`. [scripts](scripts/) contains build, check, and maintenance utilities. Scenarios that access the device are marked in the corresponding guides. For local tests, `cargo test --release --locked --offline` with dependencies already downloaded is enough. The station tests cover the shared measurement model through live sampling, simulation, history and MQTT.

## Checking a running device

From this directory, run `sh ../tools/run.sh appliance status` to view the mode and `sh ../tools/run.sh appliance verify` to check processes, data updates, the display, and history over USB. See [APPLIANCE.md](docs/APPLIANCE.md) for details and the rollback procedure.

## [Development mode with egui](../panel/README.md#development-mode-on-the-lcd)

Run `sh scripts/dev/dev.sh start` only while SnowApp and the stock startup are running. The session runs without a timer on external power. Check that readings update with `sh scripts/dev/dev.sh status`. To update only the UI without stopping polling, run `sh scripts/dev/dev.sh reload`. To return to SnowApp, run `sh scripts/dev/dev.sh stop`. The stock autostart stays in place.

## [Service, Wi-Fi, and real readings over HTTP and MQTT](docs/NETWORK.md)

`--supervise` mode watches for polling loops to exit and handles wlan0 separately. The `--wifi-status` command is available while SnowApp is running. HTTP and delivery of four real channels to an isolated Mosquitto over USB have been verified on the CGS1. A separate `--appliance` mode is installed for pairing with the display.

## [Post-reboot check](docs/BOOT.md)

On the CGS1, Rust was verified to start before SnowApp with Wi-Fi disabled. The first usable CO₂ value arrived on the fifth cycle. Temperature and humidity became available after 20 measurement pairs. For TVOC, baseline loading and the start of warm-up were confirmed. Power stayed connected.

## [Persistent history and sensor initialization](docs/STATION.md)

`--station` mode initializes the selected CO₂ sensor, SHT3x, and TVOC on an idle device and saves history to `/data/.local-air/history.sqlite3`. To read over USB without stopping the app, use `adb -d shell '/data/.local-air/appliance/air-service --device-history 24h'`. A `30d` window is also available. `--station` mode by itself does not change autostart. For continuous operation on the [CGS1](../HARDWARE.md), use [standalone startup](docs/APPLIANCE.md).

## [Detailed diagnostic recording](docs/RECORDING.md)

`record` mode temporarily stops SnowApp, reads the S8, SHT3x, and TVOC every two seconds, and hands control back to the stock app. A recording lasts from one minute to one hour. The database of real measurements is transferred to `recordings/` on the Mac. [Launch procedure and rollback conditions](docs/RECORDING.md).

## [Observing SnowApp](docs/LIVE.md)

`--observe` mode processes data from a running SnowApp without opening the sensors a second time. At 14:30 MSK on December 15, CO₂, temperature, humidity, and TVOC matched the device history. PM2.5 remained off. A separate `--probe-co2` check refused to open the busy port.

## [Simulating five metrics](docs/SIMULATION.md)

```sh
cargo run --locked --offline -- --simulate --scenario warm --at-ms 0
cargo run --locked --offline -- --simulate --scenario faults --duration 90
```

The first command prints a single snapshot. The second starts the API on http://127.0.0.1:8787/v1/state for 90 seconds. To test a disabled channel, add `--pm25-off`. Physical power to the sensors does not change.

[Power, startup, and recovery](docs/LIFECYCLE.md) are described separately. The `sh scripts/device/inspect-device.sh` command shows port owners and device state over USB without writing to the device.

## [SQLite history and settings](docs/STORAGE.md)

To keep data between runs, specify `--db demo.sqlite3`. Without this parameter, storage stays in memory.

```sh
cargo run --locked --offline -- --simulate --db demo.sqlite3 --scenario day --pm25-off --at-ms 86400000
cargo run --locked --offline -- --simulate --db demo.sqlite3 --history 24h
cargo run --locked --offline -- --simulate --db demo.sqlite3 --history 30d
```

## [MQTT and Home Assistant Discovery](docs/MQTT.md)

By default, the service runs standalone. The `--mqtt-port 18883` flag enables publishing to a separate test broker at 127.0.0.1. The additional `--ha-discovery` flag enables Home Assistant announcements. Both parameters apply only until the run ends.

## December 15, 2026 check

strace was used to observe SnowApp communicating with two serial ports and sysfs drivers. In a [separate test](docs/LIVE.md#direct-s8-check-and-automatic-rollback), Rust read 849 ppm directly over ttyS0. The watchdog automatically restarted SnowApp. Tests on the Mac and the CGS1 feed real sample frames through separate pseudoterminals. On the [standalone device](docs/APPLIANCE.md), enabling PM2.5 from the display and writing to SQLite were verified. Behavior after a complete power removal is still to be tested.

| Channel | 9600 8N1 mode | Verified frames | History at 13:00 MSK |
|---|---|---|---|
| CO₂ | ttyS0, one request about every 2.1 s | 36 from the first recording and 13 from the second | 744 ppm in the frame and in the database |
| PM2.5 | ttyS2, incoming stream about once per second | 17 from the first recording and 30 from the second | 5 µg/m³ before correction, 7.0975 after it, 8 in the database |

The counts refer to complete extracted frames. When recording simultaneously, lines from the two streams and shell output were sometimes interleaved. In the first CO₂ recording, the last read of /data/co2 before the next request matched 34 of 36 frames. In two cases, the file lagged by 1 ppm, and the next read showed the new value. The file is not used as a data source.

### CO2

[Hardware detection](src/live/hardware.rs) selects a single profile from the factory settings and checks it against the driver. [CO₂ acquisition](src/live/co2.rs) then uses that profile. Each profile has its own archive identifier.

**Sensirion SCD30 (experimental)** uses `co2_type=1`. The factory CO2SCD30::startWork sets a two-second interval and writes `1` to `scd30_triggle_measure`. On ready status `1`, refreshValue writes `0` to `scd30_read_data` and reads `scd30_co2` as four hexadecimal bytes encoding a big-endian float. [Tests](src/live/co2/tests.rs) use a simulated driver. This path assumes the factory driver has power and skips the S8 UART and ABC. Manual calibration uses the factory SCD30 reference of 405 ppm when the driver supports writing and reading it. The [PM2.5 worker](src/live/particles.rs) selects the early power sequence after checking the driver and device tree.

**Senseair S8** uses `co2_type=2`. In the factory SnowApp, the CO2Runner::run branch (0x12f5a4 → 0x130470) leads to the CO2S8 constructor (0x130650). The `FE 04 00 00 00 04 E5 C6` request matches [Senseair TDE2067, Appendix A, p. 26](https://senseair.jp/wp-content/uploads/2020/06/Modbus-on-S8-TDE2067.pdf#page=26). The S8 protocol is verified, but the module marking is unknown. In the 13-byte response, IR1 holds the status and IR4 holds ppm. The driver assembles fragments with a 2 s overall timeout, checks the Modbus CRC16, and returns an error for a nonzero status or a Modbus exception.

CO2S8::processingCacheData (0x1342b4) interprets IR4 as a signed number. For a non-positive value, the firmware substitutes 400 + the remainder of the value's absolute value divided by 20. Rust returns an error to avoid recording false readings. CO2Runner::refreshValue calls AirRunner::offsetValue (0x131678). A nonzero integer percentage offset takes priority over the absolute offset. limitRange then clamps the value to 400–9999 ppm. The calling code supplies the correction, and both offsets default to zero. Nothing is written to the sensor without the owner's request. Calibration is described in [CO₂ calibration and ABC](docs/APPLIANCE.md#co2-calibration-and-abc).

### PM2.5

PM25API::dataHandle (0x144c0c) checks a 60-byte frame with the `5A A5` header. For each group of four among the first 56 bytes, the first byte and a 16-bit little-endian number from the second and third bytes are summed. The sum modulo 65536 is compared with bytes 58–59 in big-endian. This sum does not cover every fourth byte or bytes 56–57.

The field at offset 16 is an i32 little-endian. SnowApp multiplies it by K and divides by 100. On the tested device, /data/etc/pm25_calibrate is absent, so K = 1 by default. For a known calibration, Calibration::parse and Particles::with_calibration are available. In PM25API::processingCacheData (0x145740, 0x145d1c), for x ≤ 287 the curve `1.423x − 0.0007x²` is applied and `(qrand() % 100) / 100.0` is added. Above the threshold, x + 63 is applied. The upper limit is 999. The firmware rounds to tenths, then to an integer. Rust keeps the raw value and the curve result without the random term or rounding. For 5 µg/m³, the reading of 8 in the database is consistent with this scheme. The physical PM2.5 model was not determined from a single format.

### Temperature and humidity

In firmware 4.1.8_0287, both kernel drivers are available under `/sys/devices/2005e000.i2c/i2c-3`. This directory is passed explicitly to the read functions. According to the trace, SnowApp polls each driver every two seconds, offset from each other by about one second. Testing used temporary files with the same names.

[trh](src/sensors/trh.rs) reads the SHT3x from `3-0044/temper_humidy`. For example, `24755,28985` means 24.755 °C and 28.985 % relative humidity. TRHAPI::updateValue rounds the input to tenths. SnowTempHumFixEngine::fixTemp (0x14de08) and TempFixPart::adjust (0x150024) gradually adjust the self-heating offsets. They account for Wi-Fi, display state and brightness, CPU load, power, and residual heat on restart. 0.1 °C is added to the result. Then the average of the last 20 samples is taken.

Let T and H be the rounded sensor readings, and F the average temperature before rounding. Humidity is recalculated using `H × exp(4283,78 × (T − F) / (F + 243,12) / (T + 243,12))`. The results are clamped to −20…50 °C and 0…100 % and rounded to tenths. A sample at 13:05:40 MSK gave F ≈ 22.5405 °C, with an output of 22.5 °C and 33.2 %. These values are before user offsets.

`Filter::update` takes the device state along with each valid sample. `Filter::new` lets you pass initial offsets. Restoring from a file, collecting power and display parameters, handling long gaps, and warm-up after a restart need separate verification.

### TVOC

[tvoc](src/sensors/tvoc.rs) reads the `tvoc` field from `3-0058/iaq_measure` of the voc_sgpc10 driver. The `co2_eq` field is ignored, and CO₂ comes from the selected CO₂ sensor. For `x = tvoc × 0,8`, TVOCAPI::updateValue (0x157bc0) returns x when x ≤ 218, otherwise `200 × √(x / 200)`. The result is clamped to 1…2187 ppb, and after applying the user offset, to 0…2187 ppb. A nonzero percentage offset takes priority over the absolute offset.

History stores ppb. For unit 0x3004 selected on the device, AirHandler::getValueString (0x1a49f4) divides ppb by 218.77, clamps the result to 0.005…9.999 mg/m³, and prints three decimal places. For 2187 ppb, it prints 9.999. This conversion is specific to this firmware. On startup, the standalone service restores the verified baseline. The new build adds [absolute humidity compensation](src/live/voc.rs) for supported driver versions. An empty, corrupted, or missing reading is returned as an error.

### Test coverage

87 automated Rust tests passed on the Mac and on the CGS1 with ARMv7. The remaining scenarios and acceptance criteria are listed in the [matrix](docs/MATRIX.md).

| Area | Verification | Still to verify |
|---|---|---|
| CO₂ and PM2.5 | 6 S8 tests and 9 [serial port tests](tests/serial.rs), including corrupted frames, fragmentation, timeout, and recovery | Real power, warm-up, port handoff, long-term operation |
| Temperature, humidity, TVOC | 6 [tests](tests/environment.rs), including 62 temperature samples, 43 full windows, 8 humidity pairs, the TVOC curve, file errors, and a comparison against history at 13:15 | Restart, user settings, baseline management, and calibration |
| States and history | 6 [tests](tests/history.rs), including disabled PM2.5, stale and missing values, duplicate timestamps, and both scales | Time source, on-device display |
| Power and preparation | 9 [model tests](tests/lifecycle.rs) for preparation, failures, TVOC, display, and button | Cold start, power, clocking, and physical transitions |
| Core in simulation | 8 [scenario tests](tests/simulation.rs), 8 [service and rollback tests](tests/service.rs), and a separate [QML check on Mac](scripts/checks/check-qml.sh) | UART transfer and rollback on the test rig, comparison on live data |
| SQLite | 5 [storage tests](tests/service/storage.rs) and an out-of-space test in [storage](src/simulation/storage.rs) | Physical power cut, safe placement on a persistent partition |
| MQTT | 4 publishing and Discovery tests, 2 [exchange checks](tests/service/mqtt.rs). On Mac, an additional [Mosquitto and HA test rig](docs/MQTT.md) | Home broker and recovery across networks |
| Whole application | Spot check of stock data and records in a database copy | QML, standalone launch, a day of history, Wi-Fi without WAN, no requests to the manufacturer, recovery and rollback |

Additionally, on Mac we replayed 5870 samples from tempFix.log for 09:52:48–13:08:26 MSK. Initial corrections were estimated from the first record. Across 5851 full windows, the deviation from the log did not exceed 0.00014 °C. During the log, Wi-Fi, brightness, display, and power changed. CPU load was zero. This compares computations against the log. For 96 historical TVOC points from the backup, a possible integer input was recovered via the inverse formula, and forward recomputation produced the same values. This check shows that the formula is consistent with the database, but the original readings for these 96 points are unknown.

### History

The [history module](src/history/mod.rs) builds in-memory views separately for each metric. For the current value, the calling code sets a monotonic age and a staleness limit. In the tests, the 6-second limit is chosen as an example. The daily chart uses 96 quarter-hours ending at the last elapsed boundary. When a timestamp repeats, the last valid value is used. For the month, the caller passes calendar day numbers in the local time zone along with measurements or precomputed extremes. 30 calendar days with gaps are selected. A [dedicated SQLite database](docs/STORAGE.md) stores the simulator's readings and settings.

The [copy check](examples/reference.rs) runs on Mac from station with `cargo run --offline --locked --example reference`. It requires sqlite3 and a local copy from December 14. Each of the six channels has 96 points and 30 daily rows. Because of the gap on November 28, the November 15 – December 14 window contains 29 dates. The PM2.5 tables in this copy are empty. The check compares the data against the window-building output and verifies that each QML file belongs to a section of the matrix.

AirData::setValue stores the current value in field +20 and signals the change. The stock QML display uses airdataController.airCO2 and airPM25. AirDataController::onFifteenMinutesUpdated reads the same field and calls saveAirData for type 7 (0x1275a0) and 10 (0x127570). DatabaseRunner::saveAirData checks that the DB is open and excludes 99999, then calls TableAirData::saveData. In the original copy, table_co2e_data contains 96 points at a 900 s step. In a fresh copy of Snow.db with a successful quick_check, both table_co2e_data and table_pm25_data received rows with timestamp 1797328800. At 13:15 MSK, another copy of Snow.db with a successful quick_check was checked. The last readings before the save, SHT3x at 13:14:58 and TVOC at 13:14:59, were `24910,28807` and `tvoc 531.0000000`. After replaying the thermal model and recomputing, Rust produced 22.7 °C, 32.9 %, and 291.479 ppb. All three results matched the value fields in table_temp_data, table_humi_data, and table_tvoc_data for timestamp 1797329700 to within f32 representation. The original database was not modified. A full-day comparison has not been performed yet.

## Building and testing

For the applications and both libraries in [crates](../crates/), Rust version 1.99.1 is pinned in [rust-toolchain.toml](../rust-toolchain.toml). The ARM target is added separately, and the rust-lld linker is set in .cargo/config.toml for that target only. Before the first offline test run, fetch dependencies with `cargo fetch --locked`.

```sh
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
node -e 'process.stdout.write(Buffer.from("fe0408000000000000019016e6".repeat(10000), "hex"))' > target/frames
cargo run --offline --release --example replay < target/frames
node scripts/recording/replay.cjs < target/frames
```

Both variants should print `10000 4000000`, the frame count and the register sum. ARMv7 uses the rust-lld linker. The bundled SQLite also requires a C compiler. Install Zig 0.14.1 and add the directory containing the executable to PATH, or set the absolute path in the ZIG variable.

```sh
rustup target add armv7-unknown-linux-musleabihf
zig version
sh scripts/arm-cargo.sh build --locked --offline --release
sh scripts/arm-cargo.sh test --locked --offline --release --no-run
sh scripts/arm-cargo.sh build --locked --offline --release --example replay
```

## Memory measurement

Only the replay binary, replay.cjs, measure.sh, and frames were copied to a separate temporary directory in /tmp on the CGS1. We ran `sh measure.sh`, then deleted the directory. The script runs two processes sequentially, checks the result, and sums Pss and Rss from /proc/PID/smaps during a two-second pause after processing. All three runs produced identical values.

| Process | PSS, KiB | RSS, KiB |
|---|---:|---:|
| Rust 1.90.0, static musl build | 152 | 156 |
| Node.js 6.2.1 with HA service parameters | 10,046 | 14,844 |

PSS splits the cost of shared pages among the processes that use them. During the test, the stock SnowApp and the existing HA service were running. This is memory after processing, without estimating the peak, charts, SQLite, TLS, or GPU. The comparison does not predict the finished application's usage. For reference, separate measurements of running processes showed 19.3–19.8 MiB PSS for the HA service and about 58 MiB for SnowApp.
