# Running Rust before SnowApp on the Qingping CGS1

## What we are testing

A Linux reboot via the stock BusyBox reboot produces a new boot ID, starts the drivers, and frees the UART. Board and battery power stay connected. Verifying a full power-off requires a separate experiment. Native Linux, the drivers, the initial Qt environment setup, and setting the time from the RTC are preserved.

## How the rollback works

The script on the Mac (`boot-trial`, removed on December 17, last version in commit `10d17ac`) was suited to a specific production build of the CGS1, 4.1.8_0287. It verifies the SHA-256 of the production start.sh, watchdog, and SnowApp, and checks power, free space, ADB flags, and that PM2.5 is off. The test uses a separate copy of the binary in the restricted directory `/data/.local-air/boot-once`. The path to the shared history is `/data/.local-air/history.sqlite3`. On the Mac, the `recordings/boot-…` directory stores the production startup file, the local history from before the experiment, and the check log. The directory is excluded from Git.

1. A USB rehearsal in a separate tmpfs directory checks a normal exit, error code 42, and a hang after the first confirmed cycle. Re-entering the same script must skip the trial.
2. Before the reboot, a hard link to the active startup file is saved on the same ext4 partition. The prepared and verified script atomically takes its place.
3. At stage S12, the script's first action is to verify and restore the original start.sh and call sync. If the restore fails, the trial is skipped. Running the trial in the background lets rcS proceed to ADB and the network drivers.
4. A separate `boot-guard.sh` process checked for a new boot ID, the file restore, node readiness, external power, and the absence of SnowApp and the stock watchdog. It launches `--station --duration 120 --port 18787`. HTTP listens on loopback, and MQTT and Wi-Fi control are disabled. After the wait for hardware ends, up to 45 s are allowed for the first cycle and 10 s for each subsequent cycle. The absolute limit for the child process is 165 s.
5. After two minutes, Rust closes the UART and saves a checkpoint. On a hang, the watcher checks the PID and start time of its child process, sends TERM, and, if needed, KILL. After the process exits, the stock startup branch runs, including language selection, the watchdog, and the HA bridge. The rollback does not require a connection to the Mac. On a kernel crash or power loss, automatic rollback in the current session is not guaranteed.

## Display trial

The `--panel` variant added a separate egui process to the station. It waits for the station's first cycle and runs from a restricted temporary directory. Before opening the display, it checked the parent process, start time, and collector path, as well as the absence of SnowApp and the stock watchdog. Output requires its own 720×720 DRM buffer. If DRM fails, writing to fb0 is forbidden. Network control, settings writes, and screenshots are disabled. The time-limited trial does not read the saved MQTT profile.

On each new measurement number, the panel confirms output by checking the active buffer. The first confirmation is required within 12 s, subsequent ones within 10 s. If the panel hangs, the watcher asks the collector to save a checkpoint, stops the panel, and waits for both processes to exit. Before handing back to the stock program, the script separately checks that no processes from the trial directory remain. If the kernel itself hangs, or the watcher and the process holding the open port fail at the same time, rollback within the current boot is not guaranteed.

The rehearsal uses only test processes in /tmp. Eight scenarios cover collector exit, error, and hang, normal operation of the pair, a panel error, a missing first frame, a hang after a frame, and measurements stopping while the display is running. Each one checks a single restore of the test startup. Checking the log, the daily and monthly charts, and SQLite is available separately on the Mac via `sh ../tools/run.sh test telemetry boot`.

## Reproducing

The `boot-trial` and `boot-check` commands were removed on December 17, 2026: the trial is complete, standalone startup is established, and first-time installation goes through the [USB installer](../../INSTALL.md). To reproduce, restore `tools/telemetry/src/boot` and `tools/telemetry/src/commands.rs` from commit `10d17ac`.

## Result from December 15, 2026

The `recordings/boot-cor3t444/` directory on the Mac. The Linux boot was confirmed by a boot_id change. Times below are measured from kernel start via `/proc/uptime`.

| Time | Observation |
|---|---|
| 8.97 s | Restore of the production start.sh confirmed, original inode 1320 preserved. The RTC provided the correct time. |
| 9.04 s | SnowApp and its watchdog were absent. |
| 9.05 s | The Rust process started. It owned ttyS0 and its own SQLite database. |
| 17.79 s | 885 ppm CO₂ received over USB. The first four S8 responses were rejected with codes 160, 160, 32, and 32. |
| Cycle 20 | Checkpoint with 876 ppm, 23.1 °C, and 33.6 %. |
| 129.99 s | Rust exited with code 0. 60 cycles processed. |
| 135.24 s | SnowApp, the watchdog, and the HA bridge process are running. Ownership of ttyS0 and event0 by the stock app verified. |

wlan0 was not connected during polling. Over 60 cycles, 56 usable CO₂ values and 41 complete temperature and humidity pairs were obtained. The API has no numeric TVOC values during warm-up. The baseline was accepted, 720 s was set, and raw values were read. PM2.5 remained off.

21 HTTP snapshots and the cycle log were saved. For the 15:45 MSK quarter, SQLite and HTTP showed 888 ppm, 23.2 °C, 34.1 %, and an empty TVOC field. The earlier 15:15 quarter was preserved. The temporary 15:33 checkpoint was updated to 15:44 within the same 15-minute interval. On exit, the 15:45:25 point was written. Both databases passed the integrity check.

After the rollback, the Wi-Fi connection and DHCP came back. The Node process PID matched the bridge's poll.pid. Data delivery to the home HA was not checked separately. The SHA-256 hashes of start.sh, SnowApp, and watchdog match the originals. The temporary build was deleted. The previously installed binary was left unchanged. The next boot is stock.

## Running egui before SnowApp on December 15 at 20:45 MSK

CGS1 device, Linux reboot on external power. Local recording `recordings/boot-l_d_m1f5/`. Before the reboot, the station exited TVOC warm-up at cycle 361. The 20:45 point contains 937 ppm CO₂, 25.9 °C, 32.5 %, and 949.61 ppb TVOC. At the moment control was handed to the stock program, ADB briefly dropped and came back before the one-time startup was installed.

| Seconds from kernel start | Event |
| --- | --- |
| 8.59 | The stock start.sh is already restored, SHA-256 matches. |
| 8.72 | The collector started. At the previous check, SnowApp and its watchdog were absent. |
| 9.83 | egui started. Initially the CRTC had no mode or buffer. Binding of its own buffer 15 verified. |
| 130.72 | The panel exited with code 0. 60 output confirmations, 282 frames, and 13 display releases received. |
| 130.75 | The watcher confirmed both processes exited. |
| 136.52 | The stock program again owns ttyS0 and event0, and the lock file owner matches. |
| 143.66 | The controller outputs 720×720 from buffer 14, wlan0 is up. |

The owner confirmed that readings were visible on the LCD and that swipes between cards and the quick menu worked. Over 60 cycles, the first five S8 responses were rejected with statuses 160, 160, 32, 32, and 32. 55 CO₂ values and 41 temperature and humidity pairs were obtained. The TVOC baseline was accepted. Warm-up did not finish within two minutes. All 22 HTTP snapshots lacked Wi-Fi and the MQTT publisher. PM2.5 is off.

96 time slots per day and 30 daily ranges were compared for each of the five channels, including gaps. Both database copies passed the SQLite check. 23 earlier rows were preserved, and one checkpoint was updated. The temporary directory was deleted after the logs and checksums were checked.

Median frame intervals across seven motion series were 16.81–16.82 ms, and one interval reached 84.08 ms. In the tested build, readings arriving during a gesture immediately updated the cards. After the trial, rendering new readings on these two pages was deferred until a pause in the gesture. During continuous gestures, the update runs 5 s after the last confirmation. The change was verified with a build and tests on the Mac, and a repeat measurement in boot mode is needed. Permanent autostart, full power removal, and emergency rollback on a hang of the real panel were not tested in this experiment.


At 20:50, after the stock watchdog's protection interval expired, the regular egui development session resumed. During the handoff, SnowApp did not exit on TERM. The script that is standard for this trial stopped the process after verifying that no Snow.db journal or locks were present. Checksums of the new programs and the previous display profile were confirmed. The boot trial does not repeat on the next power-on.
