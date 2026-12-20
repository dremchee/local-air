# CGS1 · power, startup, and recovery

December 15, 2026 · first-generation CGS1 · 4.1.8_0287 · [matrix](MATRIX.md) · [plan](../../PLAN.md)

## Scope of the review

We examined the factory scripts from data.tar, the symbol table, ARM calls and timers in SnowApp, QML, settings, and device logs. On the working device we checked processes, open files, and accessible system attributes. Calibration, network, power, autostart, and the display were not toggled. The state model is tested on synthetic events. [Station mode](STATION.md) controls the shared power line and S8, and starts TVOC without a hardware reset. PM2.5 has a separate profile-based [power-on procedure](STATION.md).

The installed SnowApp and the factory copy have different SHA-256 hashes. Both files are 4,925,568 bytes. The .text section at offset 0x2a7f0 with length 0x27090c matched byte for byte. The working start.sh differs from the factory one, and watchdog.sh matched. The addresses below refer to this build.

To repeat the inspection, run `sh scripts/device/inspect-device.sh` from station with a single CGS1 on USB. The script does not read Wi-Fi or MQTT profiles, does not open UART or sensors, and does not write to sysfs. The /proc snapshot shows owners at the moment of reading. It does not lock the port and does not guarantee that a process won't open it later.

## 1. Sensors

When AirDataController is created (0x127938, call at 0x127e78), the firmware enables the shared node `/sys/devices/pwm-sensor.27/enable`. Individual channels have their own procedures. The PWM and pm25_rst nodes on this device are write-only. Their state cannot be determined from the file's existence. The S8 PM2.5 sequence leaves that line alone. The SCD30 branch uses it as an additional enable after checking the board layout.

### CO2 · S8

- setting.ini selects co2_type=2. CO2Runner::run (0x12f55c) creates CO2S8 and uses `pwm-co2.29/enable` and `/dev/ttyS0`. In the December 14 log, power-on started at 23:44:11.651, was confirmed at .688, the port opened at .709, and success came at .799. serialError 13 and 0 were logged in between. These timestamps confirm the order and do not define a required warm-up time.
- CO2S8::startWork (0x136cb8) requests power, opens the port, sends a request, and waits for a response. The error branch closes the port and removes power. There is a 2 s timer for the response and a 150 ms timer for buffer processing. Request retries and sensor state are handled separately. The read command and frame checks are described in the [README](../README.md#co2).
- The separate recovery routine CO2Runner::restoreSensor (0x130f3c) starts two timers. After 240 s, startRestore calls CO2S8::restore, and after 300 s, stopRestore restores the collection state for CO₂ and POA. restore issues commands of internal types 5, 6, and 7, waits for responses, and uses a separate 6 s timer. In this build, S8::ascOn and setFrc return false. There is no basis for applying SCD30/SCD40 procedures to the S8. Physical calibration was not run. The [response simulation](../src/simulation/reset/s8.rs) checks this build's software criterion.

In `CO2S8::restore`, each of the three phases gets its own 6000 ms wait (0x137adc, 0x137c28, 0x137d74). After the second response, there is a separate 6000 ms pause before the final check (0x138808). `processingCacheData` checks CRC16 (0x1327c0), the function code, and whether the response matches the phase. For the first two responses, the echoed values are checked (0x133608–0x133e88). A wrong value in the expected register means failure. Corrupted or unrelated frames can lead to a timeout. The final two-byte function 03 response must have bit `0x0020` set (0x132cf0–0x132d18).

`startRestore` writes the result to the log (0x12f220–0x12f2dc). In `stopRestore`, the return to collection does not depend on it (0x12f1d0). The archived logs contain no confirmation of an actual procedure run. In the [reset scenario](SIMULATION.md#sensor-reset), the duration follows QML and ARM, and the responses and transmission delays are set for testing. Successfully parsing responses does not confirm the physical sensor's accuracy.

### PM2.5

- For this variant, `pwm-pm25.28/enable` and `pwm-sensor.27/pm25_rst` are present, and the `3-0061/scd30_co2` marker is absent. The 3-0061 directory exists, so the check is specifically for the file. SnowApp also has separate branches for earlier boards.
- In the PWM layout with reset, PM25API::powerOn checks the SCD30 marker at 0x1480dc. If present, it writes `1` to `pwm-sensor.27/enable` at 0x148338 before enabling PM2.5 power, reset and UART2. PM25API::staticPowerOff removes PM2.5 power, clears reset, switches the pins back to GPIO and checks the same marker at 0x149634 before writing `0` to the extra enable at 0x149884. Local Air checks the factory selector, driver and device tree, and binds recovery to the same profile. The alternate data-pm25 and reset-less layouts are outside this profile. These observations come from SnowApp 4.1.8_0287 and offline tests. The early hardware still needs a physical test.
- In PM25Runner::run and onPm25EnabledUpdated, the preparation timer starts first, then ttyS2 is opened and PM25API::isAvailable (0x14a41c) is called. This method cycles power off and on and returns true. It is not a passive presence check. In this branch, staticPowerOff (0x148f38) and powerOn (0x147c58) change power, then reset runs, and then they call the io utility to access a SoC register. The bit assignments and safe delays are unconfirmed. In the [PM2.5 workflow](../src/live/particles.rs), power operations are separated from the coefficient check.
- If opening fails, a 3 s retry timer and a counter in retryOpenPort (0x14b79c) are used. PM25API has timers of 150 ms for parsing the accumulated buffer and 10 s for dataInvalid. Per the December 15 log, the sensor was enabled at 12:56:12.648 and the port opened at 12:56:13.523. Shutdown was logged at 13:20:31.120.
- On disable, timers stop, powerOff is called, and the channel gets the Disabled status. During the inspection with `pm25_enabled=false`, SnowApp's descriptor 105 still pointed to ttyS2. On restart with PM2.5 disabled, the new process left ttyS2 closed. A lock file with the old PID remained. Do not open a second driver until the previous owner exits.
- The PM25API constructor reads `/data/etc/pm25_calibrate`, converts the number to f32, then compares it to 0.4 as f64 and to 2.5 as f32 (0x1472e4, 0x1476c0). As a result, the text 0.4 passes after rounding and 2.5 is rejected. The file does not exist on the device, and the stock K = 1. updatePM25K and multiplyPM25K are separate setting-change operations. [Calibration](../src/sensors/pm25.rs) only parses the supplied content. If the file is missing, the collector uses K = 1. A read error or invalid content yields `pm25_unavailable` before the port is opened and power is applied. After fixing the file, an off → on transition is required. A temporary file, disabling, and restarting with K = 2 were tested in `invalid_calibration_blocks_pm_until_disabled_and_reenabled`. [Particles](../src/sensors/uart.rs) applies K before dividing by 100 and applying the curve, and keeps the raw channel.

### Temperature, humidity, and TVOC

TRHAPI::powerOn and powerOff (0x151c40 and 0x151c48) return success without controlling power. The SHT3x depends on the availability of the shared line and the driver. Both channels are read together every 2 s. TRHRunner receives display, Wi-Fi, CPU, and battery state and saves the heating model to temp_fix.ini, including during prepareForShutdown. initWarmStart (0x14f1c4) checks for a time difference of up to and including 1799 seconds. [Our own service](../src/live/station.rs) restores a saved model younger than 1800 s and otherwise starts with zero compensation.

#### Heating correction on restart

Comparison with a saved copy of SnowApp 4.1.8_0287 revealed three details that matter for the model.

- On blanking, `ScreenAPI::screenOff` passes 5 to the driver and clears the on flag (0x1e4d4c). `TRHRunner::onScreenInfoUpdated` writes zero when the display is off and adds 10 to the level when it is on (0x1523d4–0x1523e8). The upper limit in `TempFixPart` is 1000 (0x14d768, 0x150030). In the [Linux data adapter](../src/live/mod.rs), levels 0–5 are treated as a blanked display. The running panel's minimum brightness is 20. On blanking, the heating contribution decreases gradually, with no instantaneous temperature jump.
- `SystemRunner::refreshCpuInfo` computes CPU load for the log and then passes zero (0x1eb2ec–0x1eb310). This input enters the calculation through `TRHRunner::onCpuInfoUpdated` (0x1523fc, 0x14e510). The previously saved CPU heating component decays along its own curve.
- On the first successful read, `TRHRunner::refreshValue` calls `initWarmStart` before the regular calculation (0x154574–0x1545e8). Within 1799 s inclusive, the heating components are restored. Then, on the first new sample, `fixTemp` runs once for each whole second elapsed (0x14f1f4–0x14f228, 0x14f7d8–0x14f7f0). Each call also updates the average (0x14eabc). The regular polling period after initialization is two seconds.

In [standalone mode](../src/live/station.rs), the age is computed from the time of the last saved sample and the time of the first successful read. If the SHT3x errors before that read, the state waits for the next cycle. With an unconfirmed date, a timestamp in the future, or an age of 1800 s or more, we start with a zero model. This differs from the absolute time difference used in the original and protects against a wrong date at boot. [Recalculation](../src/sensors/trh.rs) affects only the filter, does not add measurements to the readiness counter, and does not fill gaps in history.

Mac tests cover driver levels 0, 5, 20, 106, 990, and 1000, intervals of 0, 1, 19, 20, 61, 1799, and 1800 s, time loss, an erroneous first sample, and reopening SQLite. On the CGS1, we still need to verify the mapping between driver readings and UI level under auto-brightness, the transition from screensaver to blanking, and model restoration on warm start.

#### Channel preparation

AirRunner sets 30 s of preparation and 2 s polling. For CO₂, PM2.5, and TRH, the first valid response can end preparation early. refreshValue checks for an error count above five and whether the preparation timer is active. [Monitor](../src/lifecycle.rs) models a wait limit, six consecutive failed attempts, and recovery. This is a separate prototype policy for ready samples. On a miss, the last-success time does not change, and the client may hide stale data sooner. The Disabled state discards the sample. The exact boundary under real failures still needs confirmation.

TVOC follows a different order. TVOCRunner (0x15ac44) calls initBaseline, then estimates the age from the later of the shutdown timestamp and restore_timestamp. If the driver accepted the original calibration, preparation is computed from the table. The code at 0x15b880 and 0x15c3e0 selects the interval, and at 0x15b908 and 0x15c6e4 it uses the saved prepare_duration as a lower bound.

| Age in whole seconds | Preparation before applying the saved minimum |
|---|---|
| 0–3600 | 30 s |
| 3601–43200 | 90 s |
| 43201–172800 | 360 s |
| 172801–604799 | 720 s |
| 604800 or more, data missing or rejected | Separate initialization |

The December 14 log confirms baseline acceptance, an 850 s interval, and 720 s of preparation. The current settings have prepare_duration=720. In the December 15 log, baseline saves appear at 12:17:11 and 13:17:11. The stock save period is 3600 s. The restoreSensor branch (0x15a83c) reports 14400 s of initialization while using separate 900 s and 13500 s timers. Both timers start at the same time. In `cleanBaseline`, after 900 s the second timer is restarted for 13500 s (0x15a070–0x15a2e0). The cleanup return value is not checked. The first save attempt in the normal sequence falls at 14400 s.


Analysis of `restoreSensor` and `cleanBaseline` from the SnowApp copy in `backups/2026-12-14_00-47-49` (symbols not stripped):

1. `restoreSensor` (0x15a83c) logs "开始重置传感器" ("starting sensor reset"), stops two timers, and puts TVOC into 14,400 s initialization (0x15aa4c–0x15aa60). It then writes `KEY_TVOC_PREPARE_DURATION = 0`, `KEY_TVOC_BASELINE = ""`, and `KEY_TVOC_RESTORE_TIMESTAMP` = current time to QSettings (0x15aa6c–0x15aaf8) and starts both timers.
2. `cleanBaseline` (0x159e88) logs "clean baseline" and calls only `TVOCAPI::initBaseline` (0x15a06c), then restarts the save timer.
3. `TVOCAPI::initBaseline` (0x155cf0) executes `system("echo 1 > %1")` with the `FILE_IAQ_INIT` path, that is, `/sys/devices/2005e000.i2c/i2c-3/3-0058/iaq_init` (0x155ed8–0x155f3c). The return code is not checked. There are no other writes to the driver.

A TVOC reset comes down to three actions: erase the saved baseline, repeat `iaq_init` after 900 s, and save the new baseline after 13,500 s. The [collector](../src/live/voc.rs) runs the same `iaq_init` on every start. The [TVOC reset from the panel](APPLIANCE.md#tvoc-reset) follows this scheme.

In `saveBaseline`, the hourly timer starts before the baseline is obtained (0x15946c–0x159494). If `updateBaseline` fails, an error is logged (0x159810), the state stays `Initializing`, and a retry is expected in an hour. At zero, `AirData::countDownDuration` stops the countdown (0x123418), while `Modules/ResetSensors/TVOC.qml` still shows progress. The transition to collection happens when the baseline is obtained successfully (0x159cc8–0x159ce0). In the [simulation](../src/simulation/reset/mod.rs), this path models a separate reset procedure. On a start without an accepted baseline, the constructor stores state 0x2003. In `TVOCRunner::run` (0x15a3c0, 0x15a474), the call through offset 0x3c in the virtual method table leads to the same `restoreSensor`. This was confirmed statically against a copy of SnowApp. A successful sample in `refreshValue` does not by itself complete initialization.

The [collector](../src/live/voc.rs) tracks this stage separately from the short warm-up. The `initializing` status persists even at zero remaining time after a driver failure. We accept only a verified eight-digit baseline. In SnowApp, data goes to internal signals during initialization. In our version, until the channel is ready, we hide the value and the raw sample in the API, skip TVOC in history, and do not publish the number to MQTT. We did not add a repeated driver clear command at second 900 on startup. Its effect on measurements needs separate testing on the test rig.

In SnowApp, the transition to collection happens before the write to QSettings (0x1596fc, 0x15973c). In Rust, an SQLite failure after the baseline is accepted does not revoke channel readiness. The [test with a mocked driver](../src/live/direct.rs) checks a failure in the fourth hour, success in the fifth, and another failure in the sixth. CO₂ history continues throughout.

The stock handoff of state to the display was verified statically against a copy of SnowApp. The internal warm-up state after restoration corresponds to the `Initializing` message with a countdown in `TVOCRunner::run` (0x15a418–0x15a43c). In the full procedure, `restoreSensor` passes 14400 s (0x15aa4c). The [local panel](../../panel/src/ui/tvoc/mod.rs) treats `preparing` with remaining time for TVOC and `initializing` the same way on the display. The state in the API stays unchanged. A successful sample is still required after the timer expires.

In `AirDataController::updateState` (0x125a14) and `onChargingUpdated` (0x126f04), the power warning appears during TVOC initialization without external power if display of the warning is enabled. The `Charging` and `Full` statuses mean external power. Plugging in the cable does not close a window that is already open. `closeTVOCWarning` (0x1278c0) remembers the acknowledgment. The `data/etc/setting.ini` file in the original December 14 copy contains `[sensors] tvoc_warning_enabled=0`. The [choice migration](../../panel/src/ui/settings/screen/mod.rs) takes it into account when the corresponding field is missing from the user's own profile.

For the voc_sgpc10 driver on the CGS1, `featureset_version` is 34. It was read on December 15 at 22:33 MSK between cycles 677 and 678, with no TVOC errors in those cycles. The `absolute_humidity` node is write-only. In SnowApp, the check at 0x1565cc–0x1565e8 enables compensation for a decimal version above 31. At 0x157574, `TVOCAPI::setHumidity` (0x156c58) is called before reading `iaq_measure`. A failed write is logged, after which the branch at 0x157f24 returns control to the read.

For the latest available temperature T in °C and relative humidity RH in percent, the original formula gives an integer in mg/m³. The constants were verified at offset 0x147048 in the saved copy of SnowApp. At 25 °C and 50 %, the result is 11484.

```text
round(216.7 × RH × 6.112 × exp(17.62 × T / (243.12 + T)) / 100 × 1000 / (273.15 + T))
```

The [Rust implementation](../src/live/voc.rs) uses the latest complete pair after heating correction and before interface adjustments. Writing starts on the cycle after the pair becomes ready. If the SHT3x is temporarily lost, the last ready pair is used. Before the first pair, and with an unsupported or unknown version, nothing is written. Local tests use a temporary directory instead of sysfs. On the device, only the version was read. Whether the driver actually accepts the compensation remains to be checked with the new collector.

[tvoc_start](../src/lifecycle.rs) accounts for the age of the original baseline and the result of reading it after restoration. The [persistence tests](../src/live/voc.rs) check the first hourly save, the four-hour start, skipping until TVOC is ready, and preservation of the previous record on error.

## 2. Startup, network, and display

### What Linux starts

1. BusyBox init runs /etc/init.d/rcS via /etc/inittab. In the S??* sequence, the S12_launcher_init script sources /data/etc/init.d/start.sh. The separate system services include S30adbd and S40network with ifup. A single application launch does not replace this whole sequence.
2. start.sh loads the Qt environment, sets EGLFS 720 × 720 and evdevtouch on event0, and initializes the time from the hardware clock in UTC. If arm_passed.txt is missing and SnowTestARM is present, a factory test branch is provided. Both files exist on the device, so the normal branch is used.
3. On the working build, /data/.cgs1-ha/lang/select.sh runs before the watchdog. Next, watchdog.sh starts. If .cgs1-ha/enabled exists, the HA service boot.sh is started separately. If miio/device.conf exists, the MiIO client and helper are started separately. The original copy has no HA or language-selection additions. Installing the factory start.sh over the working version would lose them.
4. On the inspected device, the parent of SnowApp is watchdog.sh. On each pass, it counts processes via ps and grep, restores any missing SnowApp, wpa_supplicant, and udhcpc, then waits 5 s. Starting with the fifth detection of a missing SnowApp, it checks the time since the previous attempt. If less than 60 s have passed, a forced reboot is provided. The counter is not reset after a successful start during the script's lifetime. This is not a "five failures per minute" condition.

**Consequence for the replacement.** Stopping SnowApp alone is not enough. The new mode needs separate responsibility for the network and application supervision. For standalone startup, also exclude MiIO and calls to manufacturer services. The working HA service and the launch of language resources remain part of the current rollback option. On the test build, do not carry over the forced reboot on startup failure.

### Wi-Fi, DNS, and time

- wpa_supplicant serves wlan0. SnowApp scans and manages the connection via WiFiAPI and wpa_cli. The log shows a scan request followed by a result read every 62 s. This is the observed interval. WiFiRunner uses different timers depending on state.
- On restart, the /data/etc/wifi/udhcpc_wlan0 script terminates the previous DHCP client. /usr/share/udhcpc/default.script updates the routes and /etc/resolv.conf. Old lines are removed, then DNS servers are added one at a time. The file may be incomplete during the update. WiFiRunner::verifyDhcp (0x207294) can also trigger a DHCP restart. Network recovery needs a single owner.
- verifyNetwork (0x208420) uses checkPing. For the new service, track the link to the access point, IP presence, and reachability of the local HA and broker separately. Lack of WAN must not trigger a DHCP renewal loop. The working HA service already uses --watch-dns. After returning from another network, repeat [A → B → A](../../docs/HISTORY.md#wi-fi-switch-regression-test) and compare actual HA and MQTT reads. Changing the broker profile on the guest network is not required.

### Clock in SnowApp

The time path was checked against a backup of the stock firmware from December 14, 2026. The addresses refer to the saved SnowApp ARM file. The check was static. The stock interface and cloud services were not started.

1. In `data/etc/init.d/start.sh`, on line 26, the `hwclock -s -u` command loads UTC from the hardware clock into Linux. The script then continues startup. There is no separate branch here for a read error.
2. In automatic mode, `DatetimeRunner::syncNetworkTime` (`0x1dec30`) checks the connection and requests the time via `GlobalController::sendMqttMessage` with a type `41` message. The code provides a request one second after connecting, a 30-minute period, and up to 15 retries at 10-second intervals. The incoming timestamp passes through `GlobalController::syncTimestamp` and `DatetimeRunner::syncTimestamp` (`0x1e093c`) to `setTime`. This is part of the manufacturer's protocol. This function does not require the Home Assistant broker.
3. Without a connection, the Linux clock keeps running. In `QML/Modules/DateTime/DateTimePage.qml`, lines 43–63, turning off "Automatic" opens selection of time zone, date, and time. The selectors call `setDate` (`0x1dffc4`) and `setTime` (`0x1e0480`). They change Linux time via `date -s` and call `writeRTC` (`0x1dfd38`). The `hwclock -w -u` command saves UTC to the hardware clock. No write-result check or verification read was found in these functions. Recovery after an actual RTC failure has not been tested in this firmware.

In the standalone version, the time source at startup is the RK816 hardware clock. If the date is lost, [manual recovery](STATION.md#restoring-the-date-from-the-panel) remains available. A regular display adjustment changes only the display and the local schedule. [Automatic sync](STATION.md#automatic-time-sync) uses the time server from DHCP or the public Cloudflare and pool.ntp.org servers. Manufacturer servers and the broker are not needed.

### Input, display, sleep, and shutdown

| Component | Findings |
|---|---|
| Touch input | event0 is fts_ts, event1 is rk816_pwrkey, event2 is rk29-keypad. All three were opened by SnowApp, and event1 had two descriptors. ButtonRunner uses event1 |
| Button | ButtonManager starts 1000 and 1500 ms timers. A release while a timer is active produces a short press. After 1500 ms, longPressTimeout triggers a long press. main.qml opens a confirmation. Only the confirmation calls doShutdown |
| Brightness | /sys/class/backlight/rk28_bl/brightness, maximum 1000. The bh1721 light sensor is at 3-0023. ScreenAPI updates illuminance once per second and adjusts brightness at 30 ms intervals. screenOff (0x1e4d4c) passes 5 to setBrightness and clears the on flag. screenOn restores the flag and the set level |
| Display sleep | ScreenRunner::refreshScreenTimer separates screensaver and power-off timers, as well as charging and battery. 99999 means no timeout. At inspection, idle power-off was disabled on the adapter, 5 minutes on battery, screensaver 5 minutes, night 23:00–07:00. Night mode has an additional 60 s timer |
| Wake | A short button press closes the screensaver if it is open, then toggles the display state. onInterfaceTouched restarts active timers and closes the screensaver. No explicit screenOn call was found in this handler. A power change and exiting night mode can turn on the display |
| Battery | BatteryRunner polls the state once per second. The low-battery branch checks for a percentage below 10, absence of Charging and Full, and a one-time shutdownDevice flag. There is a separate substitution for an invalid percentage above 100. Do not carry the artificial value over as a reading |
| Shutdown | GlobalController::doShutdown signals prepareForShutdown, and TRHRunner saves the corrections. shutdown (0x120dec) contains sync. In Charging or Full, the code turns off PM2.5 and switches to charging mode through a restart. The other branch powers off |

During observation, /sys/power/autosleep showed off. Turning off the display, the screensaver, and system suspend are different things. There is no evidence that the kernel enters suspend every time the display turns off. The screensaver appeared at 13:25:33, and temperature logging continued at 13:27:02. The [Display and Button](../tests/lifecycle.rs) tests cover steady states and the hold threshold. In the model, power-off takes priority when timers are equal. The transition to night without a recent touch may happen immediately. Verify this and the behavior on power source changes on the test rig.

In standalone mode on December 15 after 23:00 MSK, on adapter power, both egui versions turned off the display on the readings page. Over [two intervals of about 32 s](../../panel/docs/COMPARE.md#load-with-the-display-off) at brightness 5, the kernel recorded no successful suspend transitions. The sensors kept updating. The night transition on battery and exit from the night schedule still need to be checked.

### Night mode and power source

In the saved SnowApp version, the `ScreenRunner::onNightUpdated` handler checks a separate recent-touch timer (0x1e9174) when entering night. Launching the UI and touching the display grant one minute, during which the start of night starts a new 60-second timer. If that minute has already passed, the display turns off immediately. Connecting power and pressing the button do not count as a touch. On exiting night, the display state is checked (0x1e9440), and a blanked display turns on regardless of power (0x1e97dc).

Power changes in both directions close the screensaver and reset the timers. If the change happens at night, the display turns off again after one minute of inactivity. On a short press while the screensaver is on, `onButtonSingleClicked` closes it and returns to the backlight check (0x1e877c → 0x1e8184), then turns off the display (0x1e8368). This is inferred from the original code and still needs physical verification.

In the [panel model](../../panel/src/ui/settings/screen/mod.rs), the screensaver is restored at dawn if automatic blanking closed it. From that point we start a new inactivity countdown so an expired battery timer does not turn off the display immediately. Whether the SnowApp dawn handler restarts this timer is unconfirmed. On startup without a date, the night schedule waits for the clock. If the time is lost during the night, the last set night mode persists until the time is restored. The inactivity timers keep running.

[Battery reading](../../panel/src/device/battery.rs) distinguishes `Charging` and `Full` on external power and `Discharging` on battery. A read error or unknown status does not change the last confirmed source. Until there is any confirmation, the battery timeout applies. When the capacity is unavailable or outside the 0–100 range, the icon shows a dash. These rules apply to the panel. Power checks before shutdown and updates were not changed.

On December 16, in the [warm-up test](../../panel/src/ui/tvoc/tests.rs), empty and unknown statuses arrived after a confirmed discharge. Before the fix, the panel skipped the TVOC warning. Now the charging icon, the warning, and the sleep timer use the last confirmed state until the next valid reading. If the driver is unavailable for a long time, the icon may become stale. The charge percentage is read separately.

In the [night mode check](../../panel/src/ui/mod.rs) on the Mac and in CGS1 RAM, the display header did not change on a read error. Switching from adapter to battery at night woke the display for one minute. A new inactivity timer started at dawn. After blanking, the first tap on the chart icon only woke the panel. Time, presses, and power were simulated in this test.

In /proc, /dev/mali descriptors were observed for SnowApp, miio_client, and avahi-publish-s, as well as event1 for miio_client. A descriptor alone does not prove GPU use, key reading, or the cause of a leak. Account for all processes when checking resource release.

## Next test rig check

1. Use the existing verified source copy for disaster recovery. The [S8 check](LIVE.md#direct-s8-check-and-automatic-rollback) with automatic rollback is done. Verify timer-based rollback on a hang after handing over the real port, and USB access on failure.
2. Separate application and network supervision. Before opening devices, confirm there are no previous owners and no relaunch. Until this is done, use recordings, pseudo-terminals, and [observation without opening ports](LIVE.md).
3. First, check reading already-powered channels without a reset. For PM2.5, separately determine the register assignments and safe driver control. Compare first-frame time and stabilization time, errors, and re-enabling. The physical sensor may keep warming up after a number is received.
4. On a temporary launch, check network loss, the clock, the night transition, the adapter, battery, and wake-up. Verify that all owners, history, HA, and the display are restored. Then compare a full day of operation. Autostart and cloud components on the production device have not been changed yet.
