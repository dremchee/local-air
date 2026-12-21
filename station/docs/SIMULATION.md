# Stage 3 · air-service simulator

To check [weather and outdoor AQI](../../panel/README.md#forecast-on-test-data), use the separate `forecast` example. It adds test data for the panel to the `warm` scenario snapshots. Regular simulation runs without a forecast.

From the `Qingping CGS1/station` directory, you can get a single snapshot at a chosen moment. For example, at 14.7 seconds the sixth CRC error moves CO₂ to the `abnormal` state. The command prints JSON and exits without opening a port.

```sh
cargo run --locked --offline -- --simulate --scenario faults --at-ms 14700
```

To check the interface, start the service and open the printed address in a browser on the same computer.

```sh
cargo run --locked --offline -- --simulate --scenario faults --port 8787
```

```sh
curl -fsS http://127.0.0.1:8787/v1/state
curl -fsS http://127.0.0.1:8787/health
```

`--simulate` is required. In a new database with no scenario specified, `warm` runs. The `--pm25-off` flag excludes PM2.5 polling until the end of the run, including after power is restored. A regular run replays recorded PM2.5 frames regardless of the switch on the device. The `--db demo.sqlite3` parameter enables [saving history and settings](STORAGE.md). The `--pm25-on` parameter re-enables polling of the virtual channel.

`--port 0` picks a free port. `--speed 1..120` speeds up virtual time. `--duration 30` stops the service after 30 real seconds. Without a limit, you can stop it with Ctrl+C. The `--at-ms` mode accepts 0…2592000000 ms and excludes these three parameters.

[Plain MQTT and optional Home Assistant Discovery](MQTT.md) are enabled independently of SQLite storage.

## Scenarios

| Name | What happens in virtual time |
|---|---|
| `warm` | All enabled channels are available immediately. The thermal model is pre-warmed. |
| `restart` | First PM2.5 sample at 1 s, SHT3x at 2 s, CO₂ at 2.1 s. For TVOC with an accepted baseline, the stored minimum wait of 720 s is used. |
| `cold` | Starts with zero thermal corrections. TVOC initializes for 4 hours, the other channels behave as in `restart`. |
| `faults` | 84 s cycle. CO₂ CRC corruption from 4.2 to 16.8 s, PM2.5 off from 18 to 24 s, first new frame at 25 s. PM2.5 checksum errors from 27 to 33 s, SHT3x line break from 34 to 46 s, TVOC from 46 to 58 s. The right boundary is excluded. |
| `reset` | [Sensor reset](#sensor-reset). Cancellation, no response, rejection, and reinitialization of CO₂ and TVOC. |
| `power` | All sensors off from 10 to 20 s. Previous values are cleared. The first new PM2.5, SHT3x, CO₂, and TVOC samples arrive at 21, 22, 22.1, and 740 seconds. The thermal model is preserved during a short outage. |
| `day` | Cold start on battery. Wi-Fi is off for the first hour and from 6 to 8 h. After 12 h, the adapter connects and the display turns on. Brightness drops from 400 to 40 after 15 s, and the display turns off after 30 s on battery and 60 s on the adapter. These parameters feed into the temperature correction. |

```sh
cargo run --locked --offline -- --simulate --scenario cold --at-ms 14399999
cargo run --locked --offline -- --simulate --scenario power --at-ms 20000
cargo run --locked --offline -- --simulate --scenario day --pm25-off --at-ms 86400000
```

During warm-up, `sensors.tvoc.startup_ms` shows the length of the whole interval and `remaining_ms` shows the time left. In `cold` and `day` the interval is 14 400 000 ms, in `restart` and after power returns in `power` it is 720 000 ms. [The check](../tests/simulation.rs) accounts for the countdown in `power` starting at the 20th second. At the 380th second, 6 minutes remain. After the first ready sample, the `startup_ms` field disappears.

## Sensor reset

[The scenario](../src/simulation/reset/mod.rs) replays the actions in `Modules/ResetSensors` from the stock QML and [SnowApp timers](LIFECYCLE.md). Dialog choices are made automatically. The HTTP interface is read-only. The reset branches exist only inside the simulation. Device settings, UART, and power remain unchanged.

| Time since start, s | What you can check |
|---|---|
| 1–6 and 7–12 | The virtual user opens the confirmation for CO₂ and TVOC in turn and cancels both actions. Readings match the `warm` scenario. |
| 30 | CO₂ reset is confirmed. The previous measurement disappears and a 300 s countdown starts. |
| 282.2 → 330 | The final S8 response is missing. After the timeout, readings return with a new sample, and the procedure result remains `failed`. |
| 350 → 596.3 → 650 | On retry, the response lacks a success flag. The `rejected` error is shown. |
| 400 | A separate TVOC reset is confirmed. A four-hour countdown starts. |
| 660 → 960 | In the third CO₂ attempt, all responses pass validation. At the 900th second, only CO₂ and TVOC are empty in the history. |
| 14 800 → 18 400 | The TVOC baseline could not be obtained. The countdown has ended, and the measurement remains unavailable. An hour later, the retry succeeds. |

The press timings and synthetic response delays are chosen for testing. Only in `reset` are `reset.co2` and `reset.tvoc` added to the snapshot. The `phase` field describes the procedure, `remaining_ms` is the time until the countdown ends, and `error` is the failure reason. Number availability is determined separately in `sensors`. In this scenario, `polls` counts attempts to obtain readings, excluding internal reset operations. Only fresh readings go to SQLite and MQTT.

From the `station` directory, you can immediately get the state after CO₂ returns and after the TVOC failure.

```sh
cargo run --release --offline --locked -- --simulate --scenario reset --at-ms 330000
cargo run --release --offline --locked -- --simulate --scenario reset --at-ms 14800000
cargo test --release --offline --locked --test simulation_reset
```

[Scenario tests](../tests/simulation_reset.rs) check both cancellations, the wait boundaries, and independent polling of the other channels. [The SQLite and HTTP check](../tests/service/storage.rs) restarts the process at a saved point. [The MQTT check](../src/mqtt/mod.rs) verifies availability messages and the time of the first value, without an external broker.

### Manual choice in the dialog

[Interactive](../src/simulation/reset/interactive.rs) uses the same polling and response parsing as the `reset` scenario. [The test panel](../../panel/README.md#manual-reset-check-in-the-simulator) passes the decision directly to the in-memory simulator. HTTP remains read-only. The mode does not change settings and does not access physical sensors.

Virtual sensors start with ready readings. Opening a dialog does not stop polling. Confirmation applies only to the selected channel and only after the dialog is opened. Time is counted from the decision, which is applied after the samples at the current mark. CO₂ gets three successful S8 responses and a new reading after 300 seconds. TVOC gets a baseline after 4 hours. Both countdowns can run at the same time. To test failures and retries, use the original automatic scenario.

## Data for the interface

`GET /v1/state` returns a single snapshot with `version: 1`, `simulated: true`, the `scenario` scenario, and the `now_ms` time since the start of the run. All times are monotonic in milliseconds. The simulation does not need a wall clock. `device` carries the thermal model inputs, including brightness and CPU load in thousandths. The `current_ma` field mirrors an internal firmware field. It is a nominal model input.

In `warm` at 0 ms, the separate `indices` field contains `{"pmv":0,"poa":85}`. Without a fresh temperature and humidity pair, PMV is `null`. Without fresh CO₂, only POA disappears. See [history](STORAGE.md#data-for-qml).

| Key in `sensors` | Unit | Period | `warm` at 0 ms |
|---|---|---:|---:|
| `co2` | ppm | 2100 ms | 747 |
| `pm25` | μg/m³ | 1000 ms | 8.5128 |
| `temperature` | °C | 2000 ms | 22.7 |
| `humidity` | % | 2000 ms | 32.9 |
| `tvoc` | ppb | 2000 ms | 291.479 |

- `value` contains the corrected value and `raw` the value before correction. Show the number only when `status == "collecting"` and `value !== null`. Zero is valid.
- `disabled` means turned off, `preparing` means waiting, `initializing` means TVOC initialization or a sensor reset, `stale` means the age limit has expired, and `abnormal` means a failure. In these states both values are `null`. `powered` reflects the power model. `remaining_ms` gives the countdown to the scheduled first sample.
- `sampled_ms` and `age_ms` refer to the last successful sample. Until there is one, they are `null`. After a single error, the previous number is kept until `stale_after_ms` is reached. Three `period_ms` periods are chosen. A new error does not reset the age. Six in a row move a working channel to `abnormal`. The first valid response restores readings. Before the first response after startup, missed reads count as warm-up and the channel stays in `preparing`, for 30 s in the simulator and until six consecutive errors on the device. The device also reports `abnormal` instead of `stale` when a sample expires after a failed read. The number disappears at the same age in both, as the [parity tests](../src/live/feed/parity.rs) check. Before the first station snapshot, the panel also shows “Measuring…”, not “Error”.
- `polls` counts attempts over the whole run, `failures` counts consecutive failures, and `error` contains the reason for the last error or `null`.
- `GET /health` confirms that the process is available. Channel state is checked separately. If the service is unavailable, the client must clear old values. The QML example limits the response wait to 750 ms.

One [simulation](../src/simulation/mod.rs) cycle handles four independent schedules. Temperature and humidity come from a single sample. Each request reads a ready copy. Two [HTTP](../src/server/api.rs) handlers listen only on `127.0.0.1`, accept one GET per connection, and limit headers to 4096 bytes. Network handling happens outside the snapshot lock.

## System scenarios

Each row is a repeatable trace with checked results. The tests run in `cargo test --locked --offline -p air-service`.

| Event | Virtual sensors | Device rules with controlled inputs |
| --- | --- | --- |
| Cold boot | `cold` and `day` in [simulation](../tests/simulation.rs) | `live::voc::tests::cold_start_without_clock_qualifies_locally_then_reads_again_for_storage`, `cold_start_exposes_no_calendar_or_history_before_the_first_dated_poll` |
| One hung sensor | `faults`, `corrupt_co2_does_not_block_other_sources` | `a_hung_runner_does_not_delay_the_others`, and `make stand-runners` on ARM |
| Time loss and recovery | None, virtual time is always known | `clock_loss_keeps_live_readings_but_never_dates_a_gap_or_expires_history`, `cold_clock_recovery_keeps_live_readings_and_resumes_only_with_new_samples` |
| Wi-Fi failure and recovery | `day` changes only the heat model | `supervisor::wifi::tests::cold_start_without_ap_and_dhcp_outage_eventually_recover`, `short_radio_outage_during_dhcp_backoff_invalidates_the_old_lease` |
| Broker loss | [Local broker](../tests/service/mqtt.rs) that stays silent or drops an acknowledgment | `pm_availability_uses_elapsed_age_across_clock_steps_and_reconnect` |
| Panel restart | None, there is no panel process | `frozen_panel_is_replaced_without_restarting_station`, `two_crashes_hand_back_after_checkpoint` |
| Sensor power loss | `power`, `shared_power_loss_clears_history_of_current_samples_and_restarts_in_order` | `live::particles` |
| Shutdown and low battery | None | `shutdown_requires_both_clean_exits_and_a_matching_checkpoint_ticket`, `low_charge_uses_the_clean_pair_exit_even_with_a_queued_panel_change` |

[state_contract](../tests/state_contract.rs) feeds the same readings to the simulated and the device packet and compares them. History in display units and by calendar day exists only on the device. The [service tests](../tests/service.rs) expect HTTP 404 for those forms, and `--bin air-service server::physical` checks them on the device routes.

Radio, UART timing, sensor power pins and battery behavior need a CGS1. Their acceptance steps are in [Wi-Fi](NETWORK.md), [sensors](../../docs/SENSORS.md) and [shutdown](STATION.md).

## Origin and limitations

The [recording](../src/simulation/recording.rs) cyclically repeats eight SHT3x pairs, eight TVOC values, and one [UART frame](../src/simulation/frames.rs) each for CO₂ and PM2.5. The source observations were taken at different times. The first three climate results reproduce [the 13:15 checkpoint](../README.md#history) after 71 preliminary temperature filter steps. UART values are constant, and the random component for PM2.5 is excluded. Faults, switches, and schedules are set for testing. The four hours for TVOC and the output of the first valid frame after power-on are simulation assumptions. Physical stabilization must be verified separately.

## Re-verification

```sh
cargo test --locked --offline
cargo test --locked --offline --test service rollback
QMLTESTRUNNER=/opt/homebrew/opt/qt@5/bin/qmltestrunner sh scripts/checks/check-qml.sh
sh scripts/arm-cargo.sh build --release --locked --offline
```

- [Scenarios](../tests/simulation.rs) check timings, errors, recovery, and a day with PM2.5 off. Of 96 quarter-hours, CO₂, temperature, and humidity fill 96 each, and TVOC fills 81. History is available at `/v1/history/24h` and `/v1/history/30d`, settings at `/v1/settings`.
- The [service tests](../tests/service.rs) run a separate process. The [rollback rehearsal](../tests/service/rollback.rs) uses two locks instead of UART and a byte-by-byte comparison of mock CMF, script, and settings in memory. The tests cover missing USB, active supervision, a corrupted copy, a busy port, an emergency exit, and both internal and external timers. Only the child simulator is force-terminated. Real services, files, and the hardware rollback mechanism are not involved in the test.
- The [QML client](../tests/qml/tst_simulation.qml) on the Mac reads the API via XMLHttpRequest and checks staleness, CO₂ failure and recovery, and then loss of connection to the process. The script picks a free port. The production dashboard is not connected.
- On December 15, 2026, 63 Rust tests passed on the Mac and the CGS1. For ARM, copies were run from a temporary directory in `/tmp` with `LOCAL_AIR_TEST_BIN` pointing to the absolute path of the ARM collector. For a current `make firmware` build, use `target/armv7-unknown-linux-musleabihf/firmware/air-service` from the project root and set the variable to the absolute path on the test device. A memory snapshot of the service with SQLite in the `day` scenario at ×120 speed, taken after reading the settings and a month of history, showed a PSS of 1232 KiB and an RSS of 1236 KiB. This is a one-off measurement without graphics or MQTT. Virtual days do not replace long-term testing on the device.

The production CMF, SnowApp, HA, autostart, and settings were not changed. The service does not open physical UARTs, sysfs, or Snow.db. Actual port handover, verifying the fallback to the installed SnowApp, placing the database on a persistent partition, network testing, and the production broker remain separate tasks in the [plan](../../PLAN.md).
