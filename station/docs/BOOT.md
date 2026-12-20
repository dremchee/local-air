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

## Results

The first boot trial started the Rust collector 9 s after kernel start, before SnowApp, with the production start.sh already restored. The collector owned ttyS0 and its own SQLite, received the first CO₂ value at 17.8 s, and after two minutes exited cleanly. SnowApp, its watchdog and the stock bridge then took back ttyS0 and touch input, and Wi-Fi, DHCP and all stock checksums were restored.

The second trial added egui: the panel started at 9.8 s on its own DRM buffer, the owner confirmed readings and swipes on the LCD, and the median frame interval was 16.8 ms. After the panel and collector exited, the stock program took back the display and inputs. Both trials preserved all earlier history rows.

These trials led to the permanent [standalone mode](APPLIANCE.md).
