# CGS1 standalone mode

Working configuration since December 15, 2026, for the first-generation CGS1 on firmware 4.1.8_0287. After Linux boots, the Rust collector, its supervisor, and the egui display run. They do not need a Mac. There is no session time limit. On a normal start of this branch, SnowApp, its watchdog, and MiIO do not launch. The original programs are kept for emergency rollback. The kernel, bootloader, and partitions were not changed.

## Panel development over USB

From the `Qingping CGS1` directory, run **`make panel`**. The command builds the ARM version of `air-display` with the web interface, checks the connected device, and replaces the panel until the next reboot. The display opens on the home page, and any unsaved input and the web server session end. If this build is already running, the display stays as is.

**`make panel-base`** restores the installed egui. **`make status`** shows the status without making changes. The collector, logging of readings, and autostart keep running. Testing a local build does not require waiting for a quarter-hour boundary.

With `next=promotion`, the `next-panel` and `next-station` lines show the versions assigned to the next boot. The `air-display` and `air-service` fields identify the running builds. Before replacing the panel in RAM, the manifest of the staged update, the files, and the boot script are checked. If the checks do not match, the replacement is canceled. Running in RAM keeps the next-version assignment.

[The code](../../tools/appliance/src/panel.rs) creates a temporary RAM filesystem with a 24 MiB limit in the empty `appliance/panels` directory. Existing files on flash or a foreign mount point block the switch. Before copying, free memory for the file plus another 24 MiB is required. After SHA-256 verification, launch of the new panel, counter growth, and process reconciliation, only the previous test panel in RAM is deleted. The temporary files disappear after a reboot. The full SQLite check with a 7 s interval is still performed by `sh ../tools/run.sh appliance verify`.

On the Mac, the ARM build and the [switching scripts](../../tools/appliance/src/tests/staging.rs) were tested with simulated mounting. On the CGS1 on December 16 at 10:30 MSK, the command took 23.1 s including the build (10.25 s). Panel `8a425df1`, 5,358,216 bytes in size, started in tmpfs. The panel PID changed from 291 to 6846. The collector PID 284 was unchanged, and the counters of both processes grew from 862 to 879. `/data` had 13,410 KiB free, compared to 13,411 KiB before the empty mount point was created. Web access remained disabled after launch.

The owner confirmed both numbers on the LCD and a successful "Check files" result. With the current field names, `make status` would show `air-display=8a425df1 air-service=f3b88f92 slot=ram`. The command shows the numbers from the manifest and the confirmed slot. For the main panel it prints `slot=base`, and for a test run from flash, `slot=trial`. The SHA-256 checks via the LCD command and over USB passed. Reconciling SQLite against the 10:15 export confirmed all 67 previous points unchanged plus a new point for 10:30. Seven series matched the API responses for 24 hours and 30 days.

### Checking a running device

In the `Qingping CGS1` directory, run **`make verify`**. Over USB, the command checks the processes and checksums and compares the panel and collector counters over seven seconds. Then the [history check](../../tools/telemetry/src/history.rs) reconciles a temporary SQLite copy on the Mac with the API responses for 24 hours and 30 days. It checks the RK816 clock against Linux and the presence of the latest quarter by device time. All timestamps in the report with the `Z` suffix are in UTC. The clock comparison shows that they agree. Accuracy against an external reference and timekeeping without power require separate checks.

During the first six seconds of a quarter, the previous point is acceptable. If the device started after a missed write, repeat the check after the next quarter. If the file changes during copying, rerun the command. The check does not restart programs, change settings, or schedule an update.

On December 16, with panel `33f81f1c` and collector `f3b88f92`, the check passed before the 13:00 MSK write. After the write, a repeat reconciliation confirmed all 77 previous points unchanged and a new point with CO₂, temperature, humidity, and TVOC. Seven series matched the API in both the 24-hour and the 30-day windows.

### Development log

Keep **`make logs`** open in a Mac terminal from the `Qingping CGS1` directory. You can run `make panel` in another terminal. The command shows changes and immediately saves each line to a new private `station/recordings/logs/qingping-*.log`. The path is shown at startup. Press Ctrl+C to stop recording. For a one-off check without creating a file, use **`make logs ONCE=1`**.

The [monitor](../../tools/telemetry/src/logs.rs) checks the active panel, sensor status, Wi-Fi, MQTT, and the clock over USB every two seconds. If the polling counter or panel reports stop for 12 seconds, `stalled` appears, and when they resume, `resumed`. After a connection drop, the monitor reconnects. Each record consists of selected fields. Raw API responses, passwords, client addresses, and tokens are not copied to the log. The stderr output of running programs is not captured separately.

The [test panel](../../panel/src/device/panel/trace.rs) keeps the last 24 display changes in `panel.events` in a private session directory on tmpfs. It shows the page, display mode, sensor, chart period, save error, and web access status. The timestamp at the start of each line comes from the Mac. The `+…s` value shows the frame time since the panel started. Transitions between polls are preserved. If the connection was down longer than the buffer could cover, `missed` is printed when a gap in the numbering is detected. The main panel only provides a `panel.health` snapshot every five seconds.

On December 16, replacing test panel `4a4aa142` → `c7af698a` was verified on the CGS1. The collector PID stayed 284. All 15 transitions from the buffer matched the records on the Mac, including two frames 269 ms apart. Events from before monitoring started are available only within the current panel's buffer.

### Persistent storage

To monitor from the Mac, run **`make metrics`** in `Qingping CGS1`. Once a minute, the [script](../../tools/telemetry/src/metrics.rs) reads over USB the Linux uptime, MemFree, the ext4 per-session write counter, and three Rockchip erase counters. The private log stays on the Mac in `station/recordings/metrics/`. **`make metrics ONCE=1`** prints a single line without a file. After a missed poll, a reboot, a counter reset, and on the first read, `delta=n/a` is printed. Computing a delta requires two consecutive samples.

| Data | Where and how long it is stored |
|---|---|
| LCD changes in the test panel | The last 24 events in device RAM. Older ones are evicted, with no automatic flush to NAND |
| Detailed event log and metrics | While `make logs` and `make metrics` are running on the Mac, they save separate files on the Mac |
| Polling every 2 s | [Current sample](../src/live/feed.rs) in RAM. For charts, the [archive](../src/history/archive.rs) saves one qualifying sample per quarter hour along with the thermal correction |
| Recovery state | Snapshots at startup and normal shutdown, on loss of trusted time, and the TVOC baseline roughly once an hour. Profiles are saved on change |

On December 16, from 12:28:33 to 12:31:33 MSK, the `/data` counter read 878, 878, 931, and 934 KiB. The interval with the 53 KiB increase included the 12:30 quarter, which was confirmed in the history. This counter includes writes from other processes. On the tested device, `/tmp` is mounted as tmpfs and `/data` as ext4 on `/dev/rknand_data`.

On this CGS1, the Rockchip driver reports 256 MiB of NAND. The `/data` partition occupies 112 MiB. The counters can be reread without writing to the device.

```sh
adb -d shell 'grep -E "Device Capacity|^(min|avg|max)_EC|Err Cnt|Totle Write" /proc/rknand'
adb -d shell 'cat /sys/fs/ext4/rknand_data/session_write_kbytes; df -k /data'
```

On December 16 at 10:58 MSK, the minimum, average, and maximum erase counts were 19,818, 20,070, and 20,455. Both the read and program error counters showed zero. The `*_EC` fields are in hexadecimal. The ext4 counter shows the partition's write volume for the session. It cannot be used to determine the remaining cell endurance.

## Current status and rollback

For a factory CGS1, use [USB installation and rollback](../../INSTALL.md). The development `appliance verify` and `appliance restore` commands below expect the older dashboard startup hash. Use the USB installer's `./local-air status` for a factory installation and `./local-air rollback` with its verified backup for recovery.

Run the commands from `station` with USB connected. The first two commands only need ADB and Rust with Cargo. They do not install anything.

| Command | Result |
| --- | --- |
| `sh ../tools/run.sh appliance status` | Shows the next-boot selection, the saved mode, and the latest process timestamp |
| `sh ../tools/run.sh appliance verify` | Checks the running pair twice with a 7 s pause. Verifies the PID and parent, access to ttyS0 and input, active DRM, the SQLite integrity log, current data, and two history windows on loopback. Separately reports sensor, Wi-Fi, and MQTT status |
| `sh ../tools/run.sh appliance restore` | **Exits standalone mode.** Removes the persistent launch, atomically restores the stock file, and asks the processes to end the session. If the service is running, hands control back to SnowApp, including its stock network services. Does not delete history |

To [compare load](../../panel/docs/COMPARE.md#load-with-the-display-off), run `sh ../tools/run.sh measure-appliance --seconds 32`. The command reads Linux counters at the start and end of the interval. To check night mode, wait for `mode=Off` and compare the same page at the same backlight level, with no new frames and no process restarts. In the report, 100% CPU corresponds to one core. Context switches refer to the main thread and include I/O waits. To verify the calculations without a device, run `sh ../tools/run.sh test telemetry measure`.

In steady state, `next=appliance`, `keep=yes`, and `session=ready` are expected. Between the start of boot and the readiness confirmation, the next boot is temporarily stock. The installed bundle is in `/data/.local-air/appliance`. Do not replace running files or delete this directory. The `dev.sh` script belongs to the former development mode with the watchdog paused. It does not control the standalone session.

### Moving older builds

On December 16, 2026, two update archives and an early standalone collector were moved from the device to the Mac. The SHA-256 of the three files was verified, along with 18 and 10 files inside the archives. Free space on the [data partition](../../HARDWARE.md#persistent-storage) grew from 14,857 to 21,632 KiB. Before and after the operation, `make verify` confirmed 93 points and seven series for both periods. The processes were not restarted, and the `upgrade-04` assignment with panel `b7fe18f1` was kept.

| Removed from the device from `/data/.local-air/` | Location of the copy on the Mac |
| --- | --- |
| `local-air` | `~/Qingping Backups/CGS1-<SHA-256 of USB serial number>/local-air-0649d408`, SHA-256 `0649d408e2803bcb2afa7bbacd23ac077084ab4fc970d4dc6a4cbd7b43fd102c` |
| `upgrade-01-02.tar.xz` | `station/recordings/paired-AK1EgZ/releases.tar.xz` |
| `upgrade-03.tar.xz` | `station/recordings/web-04/upgrade-03.tar.xz` |

## Updating the collector and panel together

**Previous baseline pair, from 10:01 to 18:50 MSK on December 16, 2026**

| Program | Bytes | SHA-256 |
| --- | ---: | --- |
| `local-air` | 2 554 712 | `f3b88f92b8576ab1e4c5f38b6bac70c6629096fe3f234b2ae10fe746cc46cb5e` |
| `air-display` | 4 553 016 | `f423713d00fd0055bd6b5d2c0ab39800a131a6935b2f6e43e436dd60e272e60a` |
| `manifest` | 314 | `995fe156a30af2bd7e43601a29305b5f5e29eb1d682674270dfa3719d4ff1578` |

After the 10:00 quarter was written, a SQLite copy, a verification snapshot, and a UTC export were saved on the Mac in `recordings/update-7sTbop`. The single reboot changed the boot ID. By the 14th second, the second polling cycle and the first display output were already observed. Autostart was locked in on the 22nd cycle. `next=appliance`, `keep=yes`, `session=ready`, and `previous=retained` were confirmed. The old pair with manifest `c5eb1ea2` and the test panel was saved in `/data/.local-air/upgrade-03/previous`. The active panel has version `base`.

Wi-Fi obtained IPv4 via DHCP, and the owners of DRM, input, and ttyS0 were verified. During the check, the SnowApp, watchdog, and MiIO processes were absent. The MQTT profile stayed enabled with the same revision 2 and the same file number. The broker is not connected. PM2.5 stayed disabled. After startup, [66 previous quarters and the TVOC baseline](STATION.md#history-preservation-during-updates) were verified.

At the 360th poll, 1812 ms of TVOC warm-up remained, and at 10:12:55 MSK, on the 361st poll, the first sample became available. At 10:15, the 67th quarter was written. The post-write check confirmed the previous 66 points, both pairs of executables, and a working baseline. The collector and display counters reached 434. After launch, the MQTT profile version changed from 2 to 3. At the time of the check, there is no connection to the broker.

Using data from around 10:05, 30 Mac and ARM frames were checked with [check-arm.sh](../../panel/scripts/check-arm.sh). The in-memory check covered five cards, the quick menu, the start and end of the settings, seven charts in two periods, the explanations, and the second PM2.5 scale. On the CO₂ card, three color components differed by one. The remaining frames matched. The owner separately confirmed on the LCD the transitions between readings, the summary, and the quick menu by swiping in both directions.

On December 16 at 09:50, the inactive staged copy from `recordings/paired-AK1EgZ/bundle` was replaced on the CGS1. The new copy on the Mac is stored in `recordings/update-7sTbop/bundle`. Until the next boot was assigned, collector `1943499e` and trial panel `74dedf0a` were running. During preparation, 65 SQLite quarters and seven series of the new program for both periods were checked on the device. After the replacement, 13,415 KiB remained on the partition. MQTT is enabled in the owner's profile, and there was no connection to the broker at the time of the check.

### One-time replacement of the inactive bundle

This record describes the December 16 tools. For the current procedure, see [checking a pair](#checking-a-pair-without-the-device).

At that time, `check-refresh` and `refresh` worked only with the original inactive `upgrade-03` with manifest `bee143d1` and base pair `c5eb1ea2`. The full hashes of the staged copy and the copy on the Mac are checked. The new bundle is first transferred and verified in tmpfs. Only then, under a lock shared with `arm`, is the previous staged copy moved out of the working path and the space of the two verified executables freed. The new directory is published after a second verification on flash memory. If interrupted during copying to flash memory, `.incoming` and `.retired` directories may remain. The boot selection stays unchanged in that case. The command does not replace running programs, does not change the boot, and is not repeated on top of the new bundle.

The saved `mqtt.json` stays next to the history. The installer verifies the file's type, permissions, owner, size, and inode number, and uses `/health` to check that the collector accepted the profile. The check does not require a connection to the broker. The password is not sent to the Mac. If the profile changes during the check, the assignment must be repeated after the settings are applied. On the next start, an enabled profile resumes connection attempts.

### Original staged copy at 01:04

| File in the original bundle | Bytes | SHA-256 |
| --- | ---: | --- |
| `local-air` | 2 431 528 | `7f10c27818dd2ae0f4785b1fdbf9f4c8f692d36eeb08f695a0257d8dacdb99d3` |
| `air-display` | 4 109 352 | `48055e6fc5fa366b45f12657db2a28565635bf00c5e81f0b05c3256ba97f96b8` |
| `manifest` | 314 | `bee143d1e2dc4582ead3de80c995df52cc34c14644bec52ef3c596834b594025` |

The two programs take up 6,540,880 bytes (6.24 MiB). The six files with the programs, the launch script, and the manifest take up 6,556,156 bytes (6.25 MiB). The first bundle took up 6415 KiB on ext4. The history and settings are stored separately.

### Check before assignment

The [update tool](../../tools/appliance/src/upgrade.rs) uses the `pair-b` directory. Previously, the `pending-pair` directory was used for base `abcc367c` with script `04166fb8`. The `upgrade-05` bundle for the transition from `995fe156` remains available via `inspect`. Snapshots of the transition from base `c5eb1ea2` in `upgrade-03` are available only for local checking via `inspect`. The current and assigned bundles can be compared from the `station` directory.

```sh
sh ../tools/run.sh appliance status
sh ../tools/run.sh appliance verify
sh ../tools/run.sh appliance-upgrade status
```

For the [history check before and after the update](STATION.md#history-preservation-during-updates), save a snapshot immediately before assignment. On the Mac, the [switch test](../../tools/appliance/src/tests/boot.rs) checks that on launch, failure, and rollback, the neighboring `history.sqlite3`, `display.json`, and `mqtt.json` keep their contents and inode numbers. 23 update scenarios and 11 panel migration scenarios were checked in each of the `/bin/sh` and `dash` shells.

The `build --original recordings/appliance-KzHl6E/original --bundle NEW_DIRECTORY` command saves a snapshot of both ARM builds from the `target/network-next` directories on the Mac and generates the launcher. The `check` command checks the original version, power, and space. The `stage` command transfers files to a separate temporary directory, verifies the hashes, and publishes the verified bundle with a single rename. Preparation must not be repeated on top of an existing directory. If the templates change, checking a previously generated bundle will require their original versions.

The pair bundle is first received in `/tmp` and verified there. A single script on the device copies it to `/data` and removes the partial copy itself on error. If USB disconnects after copying, `pair-b.incoming` will remain on `/data`: `status` shows it, and `appliance-upgrade cleanup` removes it. A separate `arm` command with the bundle specified assigns the new pair to boot. When replacing a pending panel, the `refresh` command first returns autostart to the current base. Before reboot, the assignment can be canceled with the `cancel` command. After assignment and reboot, the [one-time script](../scripts/appliance/appliance-upgrade.sh.in) first restores the stock startup script, then checks both bundles. On a successful migration, the directory of the previous running pair remains in `pair-b/previous`. The new pair contains `keep` and pins its launch after 20 confirmed polls. In a failure, a fallback to SnowApp is possible. After launch, check `sh ../tools/run.sh appliance verify`, data timestamps, the PM2.5 profile, TVOC, Wi-Fi, charts, and the next SQLite record.

On the Mac, the [transfer check](../../tools/appliance/src/tests/staging.rs) reproduces a local build change after snapshot creation, an interrupted transfer, file corruption, assignment, and cancellation. The [boot check](../../tools/appliance/src/tests/boot.rs) runs the script on a temporary file system, including migration and rollback errors.

### Checking a pair without the device

Run `make firmware` at the project root. From the `station` directory, you can build and check a new snapshot from two ARM files and a saved startup script. The `build` and `inspect` commands run on the Mac without ADB. A new snapshot needs a free path. The `--station` and `--display` parameters are specified together.

```sh
old=recordings/paired-AK1EgZ/bundle
dir=$(mktemp -d "$PWD/target/recovery-pair.XXXXXX")
sh ../tools/run.sh appliance-upgrade build --bundle "$dir/bundle" --original "$old/original" \
  --station target/portable/armv7-unknown-linux-musleabihf/release/air-service \
  --display ../panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display
sh ../tools/run.sh appliance-upgrade inspect --bundle "$dir/bundle"
```

Only bundles built with the current startup scripts and program names pass inspection. The [temporary file system check](../../tools/appliance/src/tests/staging.rs) includes tampering with each component and refusing to transfer an old build as a new one.

The December 16 bundle takes up 7,128,293 bytes including the switcher. It includes a shared profile check at startup and polling, rounding of readings per Qt rules, timers on small cards, address verification after Wi-Fi recovery, preserving position on both history tabs, and MQTT profile states. The collector saves readings and heating in a single transaction. If the DHCP-provided server returns conflicting responses, it checks the [next time source](STATION.md#automatic-time-sync). The panel checks the age of readings and uses shared drums for time selection and the night schedule. A manual date shift preserves access to the summary. The panel retries the forecast request after checking the city, time, and values. Both programs account for the PM2.5 launch number. Before serving an HTTP and MQTT snapshot, the collector verifies it against the saved profile. The frame age includes waiting for other sensors. Manifest SHA-256 `995fe156a30af2bd7e43601a29305b5f5e29eb1d682674270dfa3719d4ff1578`. It was verified on the Mac and on the CGS1. The panel was built without the `reset-sim` function. Physical sensor reset remains unavailable. A copy of the original staged bundle is saved on the Mac.

The [version preview](../../panel/README.md#how-to-identify-a-build) shows `local-air f3b88f92` and `air-display f423713d` for the new pair. For the original staged `upgrade-03`, the corresponding numbers are `7f10c278` and `48055e6f`. Both bundles and the failure after modifying the collector copy were checked on the Mac. The original panel `48055e6f` does not yet output these numbers.

### Compatibility of the next pair

On December 16, the initial bundle `7e5a71b2` and `9ec97af4` passed the local check, but it required the previous base and more free space. `CARGO_PROFILE_RELEASE_LTO=fat` and `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1` were used for the new build of both programs. Panel `9004e638` and collector `3af913c1`, together with four service files, take up 7,447,011 bytes. Manifest `4a93dae8`.

To check `compact-06` before the update, the following commands were used from the `station` directory. They do not change autostart. The free-space measurement utility runs from RAM and is removed after the check.

```sh
bundle=target/compact-06/bundle
previous=recordings/next-panel-A4SOKK/b7fe18f1
sh ../tools/run.sh appliance-upgrade inspect --bundle "$bundle"
sh ../tools/run.sh appliance-upgrade check-refresh --bundle "$bundle" --previous "$previous"
```

When `compact-06` was checked on the CGS1, 14,857 KiB and 38 file entries were free. From `upgrade-04/next`, only the 6,566 KiB of the panel with a single link were counted. The collector shared an inode with the running file. More than 19,817 KiB was required, including a 12,544 KiB reserve. This build was not installed.

Only during an agreed replacement does `refresh` with the same arguments verify the entire bundle in RAM, return the launch to the base, and remove the verified deferred copy. After rechecking the space, it copies the files to a separate directory and verifies them before publishing. If interrupted before the assignment is removed, the previous assignment remains, and after removal the base boots. Before assigning the new pair, run `verify --bundle "$bundle"` via `appliance-upgrade`. There is no automatic reboot.

### Update from the USB bundle

On December 16, 2026, an update via `appliance-upgrade` was tested on a CGS1 with the standalone system already installed. Collector `b9247e70` and panel `ec49cd86` were taken from the USB installer bundle. The initial installation over the factory system remains a separate test.

After one reboot at 18:50 MSK, both programs were running from `appliance` with manifest `abcc367c`. On the 22nd cycle, the check showed `session=ready`, `keep=yes`, `next=appliance`, and `slot=base`. The versions of the running programs matched those assigned for the next boot. On the LCD, touches, opening the CO₂ chart, switching to 30 days, and returning to readings were checked.

The checksums of the display and MQTT profiles matched the originals. PM2.5 remained disabled. Wi-Fi obtained an address via DHCP. Both previous pairs passed verification against their manifests. `upgrade-05/previous` holds panel `f423713d` and collector `f3b88f92`, and `upgrade-04/next` holds panel `b7fe18f1` and the same collector. If the current bundle fails, the stock fallback to SnowApp is preserved.

### Permanent update on December 16 at 22:55 MSK

Before the migration, all 18 files of the `versions.tar.gz` archive from `station/recordings/review-73c22b3.CHbtIu` and the working base files on the Mac were rechecked. The inactive `upgrade-04` and `upgrade-05` were removed. Free space increased from 14,685 to 28,249 KiB. The processes continued polling.

After `check`, `stage`, `arm`, and one reboot, the boot ID changed. On the 22nd cycle, `make status` confirmed `session=ready`, `slot=base`, `keep=yes`, `next=appliance`. `local-air 2bc72504` and `air-display 39965ba6` are running on disk and in memory. The same pair is assigned for the next power-on. 21,240 KiB remained on `/data`.

The checksums of all six files of each base matched the separate copies on the Mac. The current base was verified against `station/target/usb-pair-2bc72504-39965ba6`, and the previous one in `pending-pair/previous` against `station/target/usb-pair-b9247e70-ec49cd86`. This is the saved bundle for recovery. The automatic failure script falls back to SnowApp.

All 117 history points from before the update matched the export after boot. The checksums of the display, MQTT, weather, and HTTPS certificate profiles did not change. Wi-Fi and DHCP were restored. The web page and session responded with 200, and a settings request without login returned 401. At 22:57 MSK, a separately launched panel check rendered 13 frames with a real Ryazan forecast from Open-Meteo in RAM without output to the LCD.

At 23:00 MSK, the 118th point with CO₂, temperature, and humidity appeared in SQLite. The installed collector kept all 117 previous points unchanged. PM2.5 was off, and TVOC was still warming up. Seven series were checked over 24 hours and 30 days, including calendar boundaries and corrected data. From 22:59:55 to 23:00:17, `page=Summary mode=Active` persisted across twelve `panel.health` reads. The render counter rose from 1637 to 1648. Telemetry does not show the contents of each frame.

### Panel update on December 16 at 23:19 MSK

Panel `2f610062` was built with device assets. On the CGS1 it was launched via `appliance-panel dev --display`. Collector `2bc72504`, its PID, and its boot ID were preserved. Before and after the panel change, all fields of the 119 history points matched, as did the checksums of the display, MQTT, and weather profiles and of the HTTPS key and certificate. The web server certificate matched the one stored on the device. The main page and the session request returned 200, and an attempt to read settings without logging in returned 401.

After `appliance-promote check`, `stage`, and `arm`, the `make status` command showed `next=promotion`, `next-panel=2f610062`, `next-station=2bc72504`, `keep=yes`, `slot=ram`. Startup points to `panel-b/switch`. In `panel-b/next`, all four files were verified against manifest `0e14b42a`, along with startup script hash `0e84a22c`, the hard link to the running collector, and the `keep` marker. 16,555 KiB is free. The previous set in `pending-pair/previous` was preserved.

At 23:20, the `make verify` check confirmed cycle 752 for both programs, Wi-Fi availability, seven history series, and agreement between RK816 and Linux. To confirm the first boot from flash after the switch, check `make status`, `make verify`, and `sh tools/run.sh appliance-promote status`. Expect a new boot with `2f610062` and the previous panel `39965ba6` in `panel-b/previous`. The `--before-restart` snapshot is used only for restarting the same boot. When changing the panel, compare the `--export-iso` exports from before and after.

The macOS ARM64 ZIP from commit `feddf62` contains the same versions as `panel-b/next`. The checksums of the extracted files were verified. On an ADB simulation with the factory backup archive, transfer interruption, an empty or partially prepared base, loss of response after assignment, and repeated rollback were tested. History and the startup backup were preserved. The first installation on a physical factory CGS1 remains a separate test.

Of the 350 files in the source archive, 348 were matched against the working tree, and two more are generated during the build for dependency tracking. A separate build with Zig 0.14.1 and Cargo networking disabled produced `dc22d7d4` and `f51fd8ed`. In both builds, all three executables were checked for paths to the home and temp directories. No local paths were found. Keep a single copy of the installer for installation and confirmation.

### Reboot on December 17 at 01:17 MSK

Before the reboot, the [history snapshot](../../tools/README.md#verifying-that-a-trial-panel-becomes-permanent) was updated over USB. Temporary panel `2f3e35d7` was running in RAM. The check compared all 123 previous quarter-hours and kept 127. After the boot ID changed, panel `2f610062` and collector `2bc72504` started from flash. On cycle 25, `slot=base`, `session=ready`, `next=appliance`, `keep=yes` were confirmed. The previous panel `39965ba6` was preserved in `panel-b/previous`.

The `--startup` check confirmed the profiles and all 127 quarter-hours. The RK816 hardware clock is in agreement with Linux. Wi-Fi connected via DHCP. At 01:24 on the device, MQTT returned `auth_rejected`, and the time request to the public server ended with `udp_timeout`. A full power removal and standalone operation without the Mac require a separate test.

At 01:30 MSK, the `--after` check confirmed all 127 previous quarter-hours and a new point with CO₂, temperature, humidity, and TVOC. Before the pair update, both exports with 128 quarter-hours matched byte for byte.

### Pair update on December 17 at 01:32 MSK

For collector `588a6e14` and panel `55ec2363`, the space check showed 16,555 KiB against a threshold of 19,549 KiB including reserve. Before cleanup, the `panel-b` and `pending-pair` directories were copied to the Mac. After a test extraction, the SHA-256 of all 18 files was verified, and both retained versions were matched against local builds. The `retained.tar.gz` archive is in `station/recordings/review-73c22b3.CHbtIu/permanent.JIQ6TY/release-feddf62.tg2tZz/guard-check.bimXKyYz`. The archive SHA-256 is `f5e79fec42a5e9e5187a42c1f1ae2fa4ce2609d69904ae785d8d5f4b260686ae`.

After `prune`, 11,630 KiB was freed. Before assigning the update, both programs, power, space, SQLite integrity, and all seven series over 24 hours and 30 days were checked. At 01:32, a USB reboot was performed. On cycle 20, `slot=base`, `keep=yes`, `session=ready` were confirmed, along with startup of this same pair on the next boot. All six files of the new boot and the six files in `pair-b/previous` matched the local sets `station/target/usb-pair-588a6e14-55ec2363` and `station/target/usb-pair-2bc72504-2f610062`.

After startup, all 128 quarter-hours were checked, including observation marks, display, weather, and MQTT settings, and the HTTPS key and certificate. The TVOC baseline was preserved. 21,170 KiB remained on the `/data` partition. Wi-Fi recovered via DHCP. Standalone operation without the Mac and a cold start need to be tested separately.

At 01:45 MSK, the `--after` check confirmed the previous pair, 128 saved quarter-hours, and a new record with four active channels. PM2.5 remained off. Over ten measurements at one-minute intervals, the supervisor, collector, and panel PIDs were unchanged. After TVOC warm-up finished at 01:44, [transmission to an isolated Home Assistant](NETWORK.md#live-mqtt-over-usb) was tested.

### Pair update on December 17 at 10:25 MSK

Collector `7218a129` (2,409,980 bytes) and panel `609f7b76` (4,774,988 bytes) were installed, with manifest `484c9172`. This is the first pair with independent sensor polling (stage 4) and fallback time servers. Both programs were built as for the installer: fat LTO, `codegen-units=1`, `target/portable` directory. The local set is in `station/target/usb-pair-609f7b76-7218a129`. In the directory name, the hashes are in reverse order, with the panel first.

Before this, the `pair-b/previous` directory with pair `2bc72504` and `2f610062` was verified by SHA-256 against set `station/target/usb-pair-2bc72504-2f610062` and removed via `prune`. Free space on `/data` grew to 28,174 KiB. After `check`, `stage`, snapshot `appliance-history --before`, and `arm`, the device was rebooted over USB and was reachable again after 30 s. On cycle 27, `slot=base`, `keep=yes`, `session=ready` were confirmed, along with the same pair on the next boot.

Two minutes after startup, the collector obtained network time from a public source (`time_sync=synced`). Before the update, the sync failed because `time.google.com` was unreachable, the system time drifted 2 s ahead, and `make verify` failed the RK816 check. After the update, `make verify` passed fully, including RK816. At 10:30, the `--after` check confirmed the new boot, the retained set, and all 163 previous quarter-hours. The TVOC baseline was preserved, PM2.5 remained off, and MQTT is not connected. The pre-update snapshot is stored locally in `station/recordings/update-20261217`.

### Home Assistant dashboard disabled on December 17 at 10:58 MSK

The `/data/.cgs1-ha` service was stopped, and the `enabled` file was renamed to `disabled`, so the stock `start.sh` branch no longer launches it. Before that, the directory was saved to the Mac without `ha.token`: `station/recordings/cgs1-ha-20261217/cgs1-ha.tar`, 313 entries, SHA-256 `256c5e313cd6724c2edc0af446182ee0601c0b37f6d168916ba52ad1a55bcce5`.

At 11:10, the `/data/.cgs1-ha` and `/tmp/cgs1-ha` directories were deleted, freeing 34 MiB on `/data`. Before deletion, files that were not on the Mac were saved to `station/recordings/cgs1-ha-20261217/`, with hashes in `SHA256SUMS`:

| File | SHA-256 | What it is |
|---|---|---|
| `original.app` | `a3901653…` | factory `SnowApp` 4.1.8_0287 |
| `original.start` | `c38d532b…` | factory `start.sh` |
| `SnowApp-dashboard` | `11a35e07…` | current `/data/bin/SnowApp` with the dashboard splash screen |
| `start.sh-current` | `50422c82…` | current `/data/etc/init.d/start.sh` |

`ha.token` was not saved, and it can be revoked in Home Assistant. The current `SnowApp` and `start.sh` were not changed. Calls to the directory in `start.sh` are guarded against its absence, and the SnowApp splash screen falls back to the stock one when the selection file is missing. After deletion, the session stayed `ready`, and the `7218a129`/`609f7b76` pair is running. The stock-mode check in `tools/telemetry/src/commands.rs` still requires `/data/.cgs1-ha/enabled` and will not pass until it is fixed.

### Next update

[Version profiles](../../tools/appliance/pins.txt) link the manifest and startup script SHA-256 values verified on the computer to the update directories. The development commands target boot `857bf693` with script `080d89fb`. Both checksums were verified against the set built on the Mac. Sets for upgrading from `0e14b42a` and `c8c229e8` can be checked locally via `appliance-upgrade inspect`. For the first installation from the factory interface, use the [USB installer](../../INSTALL.md). Writing to an occupied directory is blocked. Old versions are not deleted automatically.

- `make status` shows the running versions and the next boot. The running and assigned versions should match after a permanent pair is installed.
- `sh tools/run.sh appliance-promote status` checks `panel-b`, and `sh tools/run.sh appliance-upgrade status` checks `pair-b`. With `staged=no`, there is no prepared version for the corresponding update. The `retained=pending-pair/previous` line indicates the retained previous pair.
- For panel `796d761e`, 5,070,932 bytes in size, the `appliance-promote check` command confirmed it matches the running file and refused due to space. `/data` had 14,687 KiB free, and 17,498 KiB was required including reserve and a strict lower-bound check, a shortfall of 2,811 KiB. The check does not write the panel. Before the transfer, the `stage` command rechecks space and additionally checks free file entries.

**Set with updated weather.** Collector `b9247e70` matched the installed one byte for byte. The set uses panel `875b695f`, which loads fonts from the device. Panel `796d761e` in RAM has fonts embedded. Both were built with a 30-minute forecast refresh interval. The `qingping status` command from the extracted ZIP confirmed the launch from RAM and the previous assignment `ec49cd86`. The local update set check passed with manifest `e12ac18d`. No files were transferred to the device.

On the Mac, an ADB simulation tested transfer interruption and loss of response after the startup switch during both installation and rollback. Two installations and a repeated rollback preserved the original startup file, its backup on the computer, and the test history. Stock files from the backup were used. The boot and the ARM processes were simulated.

**Set after refactoring, 22:41 MSK.** On the Mac, `2bc72504` and `adcc8a04` were built, with manifest `290fcade`. The installer checksums, the USB interruption simulation, and the 7,159,958-byte local set were verified. On the device, [only the panel in RAM was replaced](LIVE.md#on-device-check-of-the-december-16-changes). During the pair check, `appliance-upgrade check` reported 14,685 KiB of free space against 19,538 KiB required including reserve. The check stopped before any files were transferred.

The `station/recordings/review-73c22b3.CHbtIu/versions.tar.gz` archive is saved on the Mac. The SHA-256 of all 18 files matched the device. The `upgrade-04/next` and `upgrade-05/previous` directories point to a single `local-air` file taking 2,495 KiB on disk. So deleting only `upgrade-05` would free about 4,475 KiB, less than the required 4,853 KiB. The obsolete `upgrade-04` alone takes about 6,594 KiB excluding the shared file. The `prune` command does not touch it. Both copies stayed on the device until the archive was verified before the 22:55 update.

### Pair update on December 17 at 12:23 MSK

Panel `0b03586b` (4,771,916 bytes) and the same collector `7218a129` were installed, with manifest `c9e8f176` and startup script `2a517259`. Both programs were built from `c085680` with installer settings (fat LTO, `codegen-units=1`, `device-assets`, `target/portable` directory). The collector came out byte-identical to the one installed at 10:25, so the build is reproducible. The panel includes removal of the `--boot-panel` mode, reset with PM2.5 enabled, and interface changes made after 10:25. The local set is in `station/target/usb-pair-0b03586b-7218a129`.

Before that, the base `484c9172` and the previous `857bf693` were checked against the local bundles from 10:25 and 01:32 and pinned in [pins.txt](../../tools/appliance/pins.txt). The `pair-b/previous` directory with the `588a6e14` and `55ec2363` pair matched all `station/target/usb-pair-588a6e14-55ec2363` files by SHA-256 and was removed with `prune`. Free space on `/data` grew to 62,061 KiB. After `check`, `stage`, the `appliance-history --before` snapshot, and `arm`, the device was rebooted with `sync && /sbin/reboot` over USB and was reachable again after 23 s. On the 27th cycle, `slot=base`, `keep=yes`, `session=ready` and the same pair on the next power-on were confirmed. The `609f7b76` and `7218a129` pair was saved in `pair-b/previous`.

Three minutes later, `make verify` passed in full, including RK816. Wi-Fi connected via DHCP, and MQTT connected. At 12:30, the `--after` check confirmed the new boot, the saved bundle, and all 171 previous quarter-hours. The new quarter-hour contains CO₂, temperature, humidity, and PM2.5. TVOC was warming up. The TVOC baseline was preserved. The pre-update snapshot is stored locally in `station/recordings/update-20261217-0b03586b`. The new base is pinned in pins.txt.

### Restoring the pair after the collector stop, December 17 at 13:10 MSK

The supervised collector stop check at 13:01 returned the device to SnowApp as intended: the launch script removed `keep` and restored the original `start.sh`. The result of the check itself is recorded in [LIVE.md](LIVE.md). The files of the `0b03586b` and `7218a129` pair and the history stayed in place.

There were no standard commands for this case. `appliance-upgrade recover` is designed for a dropout during switchover, the retired `appliance trial` command refused to run when the base directory existed, and `appliance keep` at the time built the manifest from builds in `target/armv7-unknown-linux-musleabihf/release`. If other builds are there (here, the debug collector `8fe58e84` and the trial panel `86084c42`), the manifest check fails and nothing is written to the device. So the pair was restored manually:

1. Checked the hashes of `original`, `manifest`, and `launcher` against [pins.txt](../../tools/appliance/pins.txt), verified `sha256sum -c manifest` and the original `start.sh`, then assigned `launcher` for a single boot using `ln` and `mv`.
2. Rebooted over USB with `sync && /sbin/reboot`. The pair started, and by the 25th cycle `session=ready`.
3. Ran the `appliance keep` steps with the `launcher` already on the device: the same session checks, cycle growth within 8 s, and no stop requests, then `keep` and the `start.sh` link to `launcher`.

After that, `status` showed `next=appliance`, `keep=yes`, and `pins` confirmed the base `c9e8f176`. At 13:15, `make verify` passed in full: 175 quarter-hours, a new 13:15 quarter-hour, and RK816 matched Linux. The 13:15 quarter-hour was recorded, and the history has no gaps.

Now `appliance keep` first checks the manifest and `launcher` on the device against the `current` line in pins.txt and, if they match, pins the `launcher` already there. To restore the pinned pair after such a check, steps 1 and 2 followed by `appliance keep` are enough. A rerun on the pair already configured for automatic startup at 13:19 took this branch and refused at the `keep` marker check. The temporary file was removed, and autostart was unchanged.

Along the way, it turned out that after `sync && /sbin/reboot`, ext4 on `/data` also replays the journal at boot, as after a power loss. Only shutdown from the display closes it cleanly. A single `adb push` of a file in `/tmp` on this Mac failed twice with a protocol error, while a short script is reliably passed as an `adb shell` argument.

### Pair update on December 17 at 15:44 MSK

Installed panel `3262fde8` (4,838,164 bytes) and collector `3b7cf628` (2,416,572 bytes), manifest `55b40fa6`, launch script `9578f1c1`. Both were built from `d7fbd1b` with installer settings. The pair includes the boot logo, tile-based forecast scrolling, background weather polling, the rename to Local Air, and sensor warm-up without an error. Local bundle: `station/target/usb-pair-3262fde8-3b7cf628`.

Before that, `pair-b/previous` with the `609f7b76` and `7218a129` pair matched the local bundle by SHA-256 and was removed with `prune`, leaving 65,969 KiB on `/data`. After `check`, `stage`, the `--before` snapshot, and `arm`, the device was rebooted and was reachable after 26 s. `slot=base`, `keep=yes`, `session=ready` were confirmed. After the 16:00 write, `make verify` with RK816 and `--after` across 185 quarter-hours passed. Pre-update snapshot: `station/recordings/update-20261217-3262fde8`. The base is pinned in pins.txt.

On a cold start, the logo did not appear: the readings opened right after the factory image. When switching displays via `appliance-panel try`, the logo is visible.

### Panel update on December 17 at 16:06 MSK

Cause: after the kernel logo, the first `set_crtc` leaves the plane off until a buffer flip (`lcdc_win->state:0`). Panel `052cdb92` shows the logo again with a buffer flip after the first output. The fix is in `59989d3`. It was built from `4e81284` with this fix, with the previous collector `3b7cf628`, manifest `2f94febf`, and launch script `bb373a9e`.

`pair-b/previous` with the `0b03586b` and `7218a129` pair matched the local bundle by SHA-256 and was removed with `prune`. After the reboot, the owner saw the factory logo for an instant, then Local Air. `slot=base`, `keep=yes`, `session=ready` were confirmed. After the 16:15 write, `make verify` with RK816 and `--after` across 185 quarter-hours passed. Snapshot: `station/recordings/update-20261217-052cdb92`. The base is pinned in pins.txt.

### Permanent panel with Mali on December 18 at 15:22 MSK

The verified panel `42b8877c` from `9eaf586` was installed with `appliance-promote` alongside the previous collector `dbc7f6c9`. The `panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display` file of 6,137,940 bytes was used. The launch script `06099c95` and manifest `1162832e` were independently computed from the verified source files and the hash of the selected panel. After verification, the [list of base versions](../../tools/appliance/pins.txt) was updated.

Before restarting Linux, `appliance-history --before-restart` was taken with an explicit path to the panel. After the restart, the new boot ID, `keep=yes`, `slot=base`, `session=ready`, `renderer=mali`, and the same next-boot selection were confirmed. The original version `5b501829` was saved in `panel-b/previous`. The `--startup` check confirmed both versions, the profiles, and the preservation of 278 quarter-hours. On the 32nd cycle, `appliance verify` passed. After crossing 15:30, the `--after` check confirmed that the 278 quarter-hours were preserved and a new one appeared. On the 248th cycle, `appliance verify` confirmed 279 quarter-hours. [Renderer design and measurements](../../panel/docs/GPU.md).

### Pair update on December 18 at 01:42 MSK

Installed panel `5b501829` from `185f101` and the previous collector `dbc7f6c9`, manifest `599d3c4c`, launch script `86b7a502`. The pair includes a smaller boot logo, SVG icons, the "About this metric" page, labels on the comfort page, PM2.5 night mode, centered dialogs, and keyboards that slide up from the bottom. Bundle: `station/target/usb-pair-5b501829-dbc7f6c9`.

The `bb361369` pair from `0767421` was assigned first. It was withdrawn with `cancel` before the reboot. `cleanup` and `prune` do not remove a staged but unassigned pair, so `pair-b` was removed manually with `adb shell` after verifying that `start.sh` was linked to the base `launcher` and that the files matched the local bundle. `pair-b/previous` with the `04f4de95` and `e3198dc2` pair matched the local bundle and was removed with `prune`.

`adb reboot` hangs on the device without rebooting, and `sync && /sbin/reboot` kicked in. On the 32nd cycle, `slot=base`, `keep=yes`, `session=ready` were confirmed, and `make verify` passed with 223 quarter-hours. The `--startup` check failed: `weather.json` changed at 01:41, while the previous pair was still running and after the snapshot. The display and MQTT profiles matched. Snapshot: `station/recordings/update-20261218-5b501829`. The base is pinned in pins.txt.

### Pair update on December 17 at 23:30 and 23:50 MSK

At 23:30, panel `04f4de95` and collector `e3198dc2` from `6901b5b` were installed, manifest `7b70555d`: TVOC reset, a PM2.5 night mode toggle, and the new names "Corrections" and "Sensor calibration". Before that, `pair-b/previous` with the `be48a4a2` and `76d8dfc1` pair matched the local bundle and was removed with `prune`. The `--startup` check confirmed 215 quarter-hours. The collector read HR32 for the first time: `abc_hours` 180, no write was performed.

The station did not report `tvoc_reset_run` until the profile had the field, so at 23:50 collector `2b54d02b` from `c29e002` was installed with the previous panel, manifest `7b5ecd77`. The previous pair `4ff309b1` and `76d8dfc1` was removed with `prune`, and its copy on the Mac is `station/target/usb-pair-4ff309b1-76d8dfc1`. The owner enabled PM2.5 with the "Every 15 minutes" night mode: between runs `pm25_paused: true` and power is cut, and 17 µg/m³ was recorded in the 23:45 quarter-hour. The `--before` snapshot failed on the night pause before the tool was fixed. After boot, `slot=base`, `keep=yes`, `session=ready`, and `--startup` confirmed 216 quarter-hours, with `tvoc_reset_run` equal to 0. Snapshots: `station/recordings/update-20261217-04f4de95` and `update-20261217-2b54d02b`. The base is pinned in pins.txt.

### Pair update on December 17 at 16:37 MSK

Installed panel `be48a4a2` and collector `76d8dfc1` from `571cbec`, manifest `31ed3286`, launch script `b972b183`. The pair includes uniform tile labels, removal of the Qingping cloud tiles, and a time server list without `time.google.com`. Bundle: `station/target/usb-pair-be48a4a2-76d8dfc1`.

`pair-b/previous` with the `3262fde8` and `3b7cf628` pair matched the local bundle by SHA-256 and was removed with `prune`. The device was reachable 25 s after the reboot, and on the 27th cycle `slot=base`, `keep=yes`, `session=ready` were confirmed. After the 16:45 write, `make verify` passed in full, including RK816 and 188 quarter-hours. The `--after` check failed because at 16:43 the owner switched the weather source to Open-Meteo and `weather.json` changed. The display and MQTT profiles matched. Snapshot: `station/recordings/update-20261217-be48a4a2`. The base is pinned in pins.txt.

### Panel update on December 17 at 17:32 MSK

Installed panel `4ff309b1` from `baf8c8e` with the previous collector `76d8dfc1`, manifest `054b1bc8`, launch script `932a9e37`. New: faster transitions between displays, [measurements in COMPARE.md](../../panel/docs/COMPARE.md). `pair-b/previous` with the `052cdb92` and `3b7cf628` pair matched the local bundle by SHA-256 and was removed with `prune`. The device was reachable 25 s after the reboot, and on the 27th cycle `slot=base`, `keep=yes`, `session=ready` were confirmed. After the 17:45 write, `make verify` with RK816 and 192 quarter-hours and `--after` across 191 previous quarter-hours passed. Snapshot: `station/recordings/update-20261217-4ff309b1`. The base is pinned in pins.txt.

### Normal shutdown on December 17 at 12:50 MSK

On the same pair, the device was shut down via confirmation on the display, then powered on with the button. No separate snapshot was taken before shutdown. Verification used the `cold-20261217/restart.json` snapshot from 12:40. When mounting `/data`, the kernel did not report ext4 journal recovery, so the file system was closed cleanly, unlike with a hard power loss. 30 s after boot, `status` again briefly showed `next=stock` with `session=starting`, and by the 25th cycle `next=appliance`, `session=ready`, `slot=base`.

`--startup` confirmed the new boot, the same base and profiles, RK816 matched Linux, and 173 quarter-hours were preserved, including the one written at 12:45. At 13:00, `make verify` passed in full, and `--after` confirmed the preserved quarter-hours and the new record. The TVOC baseline remained from 11:44: after three restarts in a row, the sensor warmed up again each time, and it was too early to save a new baseline.

### Power loss on December 17 at 12:42 MSK

On the `0b03586b` and `7218a129` pair, after TVOC warm-up at 12:40, the `appliance-history --before-restart` snapshot was saved (`station/recordings/cold-20261217/restart.json`, 172 quarter-hours, five active channels). USB and the adapter were disconnected, and the device was turned off by holding the power button. The power controller cut power to the board immediately, without a normal shutdown or save: on the next mount of `/data`, the kernel reported `EXT4-fs (rknand_data): recovery complete`. The device was then powered on with the button without USB.

Right after boot (uptime 28 s), `appliance status` once showed `next=stock` with `session=starting`. After 15 s, `start.sh` and `launcher` were still the same file (inode 867, `2a517259`), and `appliance-guard.sh`, the supervisor, the collector, and the panel were running, without SnowApp, watchdog, or MiIO. On the 25th cycle, `next=appliance`, `keep=yes`, `session=ready`, `slot=base` were confirmed. The early `next=stock` apparently indicates only an incomplete session startup.

`--startup` confirmed a new boot, the same database, the same profiles, and all 172 quarter-hour intervals, and RK816 matched Linux. At 12:45, `make verify` passed completely, Wi-Fi connected via DHCP, and MQTT was connected. The `--after` check confirmed 172 saved 15-minute intervals and a new post-boot record: CO₂, temperature, humidity, and PM2.5, with TVOC warming up. The TVOC baseline was preserved. A normal shutdown through the on-display confirmation and long-term operation without the Mac remain separate checks.

### Trial panel on December 17 at 12:02 MSK

Before the new pair, the test rig passed `make stand-check` (peak memory 59 MiB of 220) and `make stand-runners` (the independent polling scenario and 233 station tests on ARM). Then `make panel` from commit `20a2245` launched trial panel `86084c42` (SHA-256 `86084c4250fd924fd92543f2dd79f830edb4ad9436be1d3bcdd6cdc6ca201f0e`) in RAM. Collector `7218a129` kept running without a restart. This is the first build without `--boot-panel` mode.

After 20 s, `make verify` passed completely: the display keeps up with polling (cycle 2922), all five sensors are active, Wi-Fi is on DHCP, MQTT is connected, RK816 matched Linux, and 170 quarter-hour intervals and the 24-hour and 30-day series were reconciled. The `trusted synced public` clock, the TVOC baseline, and the heating correction are valid. Autostart was not changed: after a reboot, `609f7b76` starts again.

### Repeating the first installation after a USB disconnect

In the December 16 bundle with collector `d81fc8a0` and panel `875b695f`, the [installer](../../tools/appliance/src/usb.rs) checks on a repeated `install` that the files on the device belong to this build. Before scheduling a trial launch, it calls `--setup-station` even if the SQLite file exists. The [collector](../src/live/station.rs) finishes creating the schema and importing missing parameters, writes the board profile last, and checks database integrity. If the profile is already written, there is no repeated import. An unknown profile or readings without a profile stop the installation. The database path must not be a link to another file.

Two post-interruption installation states were reproduced on the Mac. In the first case, SQLite had only created an empty file. In the second, it had saved the schema without a profile. Before the fix, the first situation blocked reinstallation, and in the second, a launch of an unprepared collector could be scheduled. After the fix, the [USB tests](../../tools/appliance/src/tests/staging.rs) complete both attempts. In a separate test with real SQLite, the contents of an already configured database with readings matched byte for byte before and after repeated preparation.

For the unpacked ZIP, checksums and reading the status of the working CGS1 were verified. Using ADB emulation on a copy of the stock files, both variants of interrupted database preparation were tested, along with a transfer drop, a lost response during scheduling and during rollback, reinstallation, and rollback. ARM program execution was emulated during this. The launch on the working device was not changed. The first installation on a separate factory CGS1 is still pending.

The source archive was verified by a separate build on the Mac with Zig 0.14.1 without the `panel/private` directory, backups, or Cargo network access. In a different directory, the build produced `bccd9fd0` and `e7a9a69a`. The temporary directory path and the home directory path were not found in the three executables. The builds do not match byte for byte. `install` and `keep` require a single installer instance.

### Process check at startup

In the factory copy, `data/bin/miio/miio.sh` starts the client and a separate script, `miio_client_helper_nomqtt.sh`. The helper can remain on the system after the client exits. Before starting the standalone pair, the [supervisor script](../scripts/appliance/appliance-guard.sh) checks both processes, the truncated name `miio_client_hel`, and the MiIO exchange utilities. If a conflict is found, it returns code 4 before starting the collector. The [panel](../../panel/src/device/station_panel.rs) also detects the helper being launched via sh and BusyBox. The checks do not stop other processes. The emergency fallback script to the factory system is preserved. Such a fallback can result in a normal MiIO launch.

On the CGS1, `pidof` did not find the two running scripts by file name. Both processes were named `sh`. So after the shell check, the [standalone collector](../src/supervisor/appliance/mod.rs) additionally checks `/proc` before starting worker processes and managing Wi-Fi. It shares a [common name list and path parsing](../../crates/device-paths/src/vendor.rs) with the panel. For `sh`, `ash`, and BusyBox, the path to the running script is taken into account. A mention of the file in another command's arguments does not block startup. The check is repeated before Wi-Fi changes.

58 `sh ../tools/run.sh test appliance guard` scenarios were run with system commands substituted on the Mac. On December 16, the shell launch check reproduced the collector missing the MiIO helper. After the fix, four network supervision tests and seven panel tests passed on the Mac and in RAM on the CGS1. In build `9ec97af4`, a separate `--wifi-status` run confirmed the Wi-Fi connection and DHCP operation. The autostart collector was not replaced. The process check does not confirm the absence of network requests. Verification from the moment the device powers on requires a gateway log.

### Archive of the first two upgrades

On the Mac, `station/recordings/paired-AK1EgZ/releases.tar.xz` holds `upgrade-01`, `upgrade-02` (not scheduled for launch), and its panel `a4fb2ae0`. The archive SHA-256 is `70488850ca2982dd0b2f11b1849886d918c8611838fcb13c6bfbb7c01a951b56`. All 18 files were verified against `hashes.txt` when unpacked into the device's tmpfs. After the archive was written to the persistent partition, it was read back and verified before the unpacked copies were deleted. 7839 KiB and 21 file entries were freed.

To inspect it, unpack the archive into a separate empty directory on the Mac and run `shasum -a 256 -c /path/to/hashes.txt` in it. The archive contains a regular copy of `upgrade-02/next/local-air`. When that upgrade was prepared, the file was a hard link to the working collector. The old scheme for promoting a single panel to primary requires such a link and the corresponding slot. Do not unpack the archive over a running bundle.

## Trial display update without stopping sensors

**December 15, 2026.** A bundle with panel switching support is installed on the device. Use the commands below. Replacing the active binary or stopping the panel with a signal can trigger an emergency fallback.

Run the commands from `station` with USB connected.

| Command | Action |
| --- | --- |
| `sh ../tools/run.sh appliance-panel check` | Checks running processes and the local ARM build. Prints the active version ID and the file hash for the trial |
| `sh ../tools/run.sh appliance-panel try` | Transfers the new build, verifies SHA-256, asks the supervisor to switch only the display, and checks that cycles advance and the collector PID is unchanged |
| `sh ../tools/run.sh appliance-panel base` | Restores the original egui from the installed bundle without starting SnowApp |

For `check` and `try`, you can specify `--display PATH`. The script verifies the selected ARM build, calculates space based on its size, and transfers a copy with the installed display filename to the existing temporary directory. This keeps the previous file in the standard build directory for reverting via `try`. The `base` command always selects the bundle's original panel.

Switching the display closes the current interface. The new panel opens the home screen. Unsaved changes and menu position are lost. Hashes are for content verification, and you should load only a trusted local build. Each new file takes up space in `/data/.local-air/appliance/panels/<sha256>/air-display`. A repeated trial uses the previously verified file. The script leaves these files on disk and keeps at least 12 MiB free. The version selection lasts until reboot. The base egui will start next time. The trial version does not change start.sh, the manifest, or the base build.

The supervisor accepts the request from the current session's private directory and, before closing the display, checks the owner, permissions, absence of links, and the hash. Switching is blocked during shutdown. The old panel must exit before a new DRM session opens. `panel.version` confirmation appears after two increasing cycle numbers from the panel. If the trial version fails to start, hangs, or crashes, the supervisor starts the base egui. If the base version fails again, the stock emergency fallback is kept. If the check on the Mac was interrupted, verify the state with `status`, `verify`, and `sh ../tools/run.sh appliance-panel check` before the next attempt.

On the Mac, acceptance and rejection of transfer, partial upload, checksum, switching and reverting, hangs, startup errors, and crashes before and after confirmation were tested. To repeat, use `sh ../tools/run.sh test appliance staging` and `cargo test --release --locked --offline supervisor::appliance`. On the device, starting the trial panel, reverting to the base panel, and restarting the trial panel in the same session were tested. The results are below.

## Promoting the trial panel to primary

On December 16, 2026, the pending bundle `upgrade-04` was updated. Panel `af147a0c` with named city support was assigned in place of `33f81f1c`. The collector remained `f3b88f92`. The files in `upgrade-04/next`, the `4b85c710…` manifest, and the launch link were verified. After the assignment, 15,166 KiB is free, with status `next=promotion`, `keep=yes`. The panel continued running in RAM. Verifying launch from flash memory is pending until the next reboot. [Web access](../../panel/docs/WEB.md) is off on first launch. The panel remembers the owner's choice.

A backup of the previous upgrade is stored on the Mac in `station/recordings/web-04/upgrade-03.tar.xz`. The archive SHA-256 is `7d27de5eeb1c40ac38ecf1de8377612af5a5fc90658616637434f621378989e0`. Before the original directory was replaced, all ten files were verified on both systems, and the archive was read back from flash memory. To verify, unpack the archive into an empty directory and run `shasum -a 256 -c /path/to/recordings/web-04/hashes.txt` in it.

The [script](../../tools/appliance/src/promote.rs) checks the current base against the `current` line in the [version profiles](../../tools/appliance/pins.txt) and requires the selected panel to already be running in the trial slot. None of the commands reboot the device. Run them from `station` with USB connected. For `check`, `stage`, and `arm`, you can specify `--display PATH_TO_PANEL` to verify against the saved ARM build.

| Command | Result |
| --- | --- |
| `sh ../tools/run.sh appliance-promote status` | Shows the next-boot script, whether prepared files exist, and the base version hashes |
| `sh ../tools/run.sh appliance-promote check` | Verifies the process version on the LCD, the local ARM build hash, collector operation, the original bundle, and available space |
| `sh ../tools/run.sh appliance-promote stage` | Creates `/data/.local-air/panel-b`. Requires an ARM build of the `appliance-space` example. Boot remains unchanged |
| `sh ../tools/run.sh appliance-promote arm` | Schedules the switch for the next boot. After the pending bundle is verified, `dev` and reverting from RAM via `base` are allowed. For `try`, cancel the scheduling first |
| `sh ../tools/run.sh appliance-promote cancel` | Restores the previous boot script before a reboot. Keeps the prepared files. Also works with the collector stopped: only the base bundle and the `switch` link are checked, including `upgrade-04` |
| `sh ../tools/run.sh appliance-upgrade cancel` | Same for the scheduled `pending-pair` or `upgrade-05` pair |
| `sh ../tools/run.sh appliance-upgrade cleanup` | Deletes copies on `/data` left after a USB disconnect: `*.incoming`, `*.XXXXXX`, and their `.old`. Deletes only known file names. Leaves and reports a directory with unrelated files or a scheduled `switch`. `status` lists such copies as `leftover=` lines |
| `sh ../tools/run.sh appliance-upgrade prune` | Deletes upgrade directories that only have `previous` left after a successful switch, including `pending-pair/previous`. Requires the boot to point to the verified base bundle. Save a copy of the previous version on the Mac beforehand |
| `sh ../tools/run.sh appliance-upgrade pins` | Verifies the base the device booted from and prints a new version of the `tools/appliance/pins.txt` lines if that base is not there: the new base becomes `current`, the replaced one moves to `archived`, and an outdated `previous` with `pending-*` directories is not changed. Does not modify the file, and the lines are reviewed and committed manually |
| `sh ../tools/run.sh appliance-upgrade recover` | If power was lost between the two renames during a switch: stock boot, no base directory, and one upgrade directory has `previous` and `next`. Restores the verified `previous` in place of the base. Autostart is then enabled separately |

The panel and the collector read the same `mqtt.json`. Its schema number is embedded in both programs as the string `LOCAL_AIR_MQTT_PROFILE_SCHEMA_N`. Builds without this marker use schema 1. Before `check`, `try`, and `dev`, `appliance-panel` downloads the installed `air-service` binary and refuses to proceed if the panel's number differs. The pair in `appliance-upgrade` is checked the same way. The number is incremented only if the previous program cannot read the saved profile.

If you need to replace an already armed bundle before rebooting, first run `check-refresh --display NEW --previous COPY` through the same script. NEW must match the panel running in RAM, and COPY must match the panel file in the pending bundle. To replace it, use `refresh` with the same arguments. The script reverts the launch to the base version before freeing space and verifies the new bundle. Only a separate `arm --display NEW` arms it for boot. If interrupted, check `status`, the contents of the update directory, and the panel lock before retrying.

During `stage`, the script copies the verified panel to flash memory because the trial slot in RAM is lost on reboot. After `arm`, on the next boot the script first restores the independent stock startup file, then verifies both bundles and switches the directories. The previous base version remains in `previous` inside the update directory (for panel `2f610062` this is `panel-b/previous`). If a crash occurs between directory renames, the next boot stays on the stock path.

**Panels share a collector.** In a single-panel update, the file `next/air-service` is a hard link to the active collector. Overwriting it in place will corrupt both versions. If only the new panel fails verification, the script tries the previous pair. If the shared collector is corrupted, it immediately hands control to the stock startup. If the new pair started but the supervisor ended the session due to a repeated panel failure, the stock startup is also used. On this device it brings back SnowApp with the dashboard.

The [switchover test](../../tools/appliance/src/tests/boot.rs) on Mac covers seven failure scenarios with a shared copy of the collector, including an interruption between renames. In each case, the remaining startup script was rerun with a cleared temporary directory. Checksums and inode numbers of the history, settings, and key files were verified on test data. The supervisor processes and SnowApp were replaced with stubs. Failure on a physical CGS1 remains a separate check.

After a successful boot, check `sh ../tools/run.sh appliance-promote status`, `sh ../tools/run.sh appliance-panel check`, and `sh ../tools/run.sh appliance verify`. Expect `previous=retained`, the new panel's hash on the base file, active version `base`, and advancing cycles. Tests on Mac run through `sh ../tools/run.sh test appliance staging` and `sh ../tools/run.sh test appliance boot`.

## How the protection works

1. S12 sources the [startup script](../scripts/appliance/appliance-start.sh.in). In a separate process, it restores a verified copy of the original start.sh before the devices are opened and checks the manifest. Other Linux services, including ADB, continue starting.
2. The [boot script](../scripts/appliance/appliance-guard.sh) tries to set the time from the RTC and waits for the board's device nodes. In the new build, if the RTC fails, it passes `LOCAL_AIR_RTC_FAILED=1` to the child process for [running without a date](STATION.md#cold-start-without-a-date). When creating a bundle, `sh ../tools/run.sh appliance-upgrade build` checks that both ARM binaries support this mode. It creates a private tmpfs directory for the current session and launches `air-service --appliance`. The [parent](../src/supervisor/appliance/mod.rs) holds the supervisor lock. Before publishing `wifi.lock` or starting the collector, it checks for an [interrupted settings reset](../../panel/README.md#interrupted-settings-reset). If a record exists, the base display has 18 seconds to complete recovery and remove the record. A timeout, invalid record or unsuccessful exit stops Local Air startup. The collector opens HTTP on 127.0.0.1:18787, the CO₂ port, and SQLite. The first completed cycle allows the panel to start. Opening a busy port aborts the launch.
3. The [panel](../../panel/src/device/station_panel.rs) checks the shared parent process, start time, launch arguments, and private directory. After rendering the first frame, it checks the DRM buffer binding. Subsequent confirmations every 5 s are tied to the number of the last poll. Liveness is checked even when the display is off. In the new build, the parent publishes to `pair.health` the number of the collector's completed cycle (`cycle`) and of the last poll accepted by the panel (`displayed`). During a swipe, this number may run ahead of the on-display digits. If the panel received data before the collector finished with SQLite, the confirmation waits for the corresponding cycle to complete. When the panel is replaced or exits, the `pair.health` and `panel.version` files are deleted.
4. After each program's first confirmation, no progress for 12 s counts as a failure. If the panel stalls once, only egui is restarted. On a repeated panel failure within 120 s or loss of the collector, the supervisor ends the session. If the collector responds, it saves a checkpoint before exiting. The script waits for the devices to be released and launches the stock path. A kernel hang or simultaneous loss of all watchers is not covered by this protection.
5. To make the launch permanent, the new build requires two consecutive reports with both numbers increasing and the last `displayed` at least 20. The panel may lag the collector by up to six cycles. If the collector is ahead, `shutdown.token` is missing, or a stop is requested, the launch is not made permanent. An early failure leaves SnowApp booting. On the production device, the first standalone launch was a trial. The switch to permanent mode was done with the `keep` command from the same session.
6. Shutdown via the button requires confirmation on the display, a one-time request, clean exit of both processes, and confirmation from the closed database. On external power, the stock charging mode is used. Physical shutdown in this mode has not been tested yet.

### Supervisor loss test

In the new build, `--station-panel` asks Linux for `SIGKILL` when the parent thread exits. Immediately afterward, the program checks the parent via `/proc` to detect an earlier exit as well. The panel is launched from the supervisor's main thread. During a normal shutdown, it waits for the panel to exit. If the supervisor is lost, the collector saves history the same way as before.

The [container test](../../panel/examples/guard_loss.rs) runs the real panel binary with a simulated supervisor and collector. After the first status request, the test stops the panel with `SIGSTOP`, checks for state `T`, terminates the supervisor, and checks the panel's termination signal. On Linux ARM64, before the fix the panel stayed stopped, and after the fix it exited with `SIGKILL`. The test does not open the physical display.

Run from `panel` with Docker-native Linux binaries and the current paths from `device.toml`. When cross-compiling, set `out` to the build directory for the target architecture. ARMv7 emulation via QEMU on Mac alters the process information visible in `/proc` and is not suitable for this test.

```sh
cargo build --release --locked --offline --bin air-display --example guard_loss
out="$PWD/target/release"
docker run --rm --network none --read-only --cap-drop ALL --security-opt no-new-privileges \
  --tmpfs /tmp:rw,noexec,nosuid,size=1m \
  -v "$out/examples/guard_loss:/data/.local-air/appliance/air-service:ro" \
  -v "$out/air-display:/data/.local-air/appliance/air-display:ro" \
  --entrypoint /data/.local-air/appliance/air-service busybox:1.37
```

The BusyBox container requires statically linked binaries. On Linux with glibc, specify the musl target for your architecture or use an image with the matching system libraries.

## Low-battery shutdown

In the new local build, the [power watcher](../src/supervisor/appliance/battery.rs) replicates SnowApp's threshold. In the original, `BatteryRunner::refreshBattery` compares the integer percentage with 9 (0x1d6044) and calls `shutdownDevice` (0x1d610c) once. Low-battery triggering has not yet been tested on CGS1.

In permanent mode, after the launch is confirmed, the watcher reads `capacity`, `present`, and `status` as the sensor and display counters advance. It needs two samples between one and under six seconds apart, typically two seconds. In both, the battery must be present, discharging (`Discharging`), and reading 0 to 9%. At 10%, with power connected, on a read error, a panel change, or a long pause, the count restarts. The double check guards against a single false zero.

A trial boot does not enable this feature. It requires the current session's ready marker, the `keep` file, and a confirmed link between `start.sh` and the next-boot script. Usually this is a hard link to `launcher`. When switching from trial to permanent mode, the check starts working in the same session. If the program pair is not ready yet, has hung, or the battery sensor is unavailable, do not rely on this feature for automatic shutdown.

**Pending update.** When a new panel or pair is armed, the installer replaces `start.sh` with a hard link to `switch` while the previous collector keeps running. Collector `2bc72504` skips low-battery automatic shutdown in this state. On CGS1, on December 17 at 00:18 MSK, the link to `panel-b/switch` was confirmed with `keep` and session readiness intact. Until the collector is updated, do not leave the device discharging unattended while a replacement is armed.

The fixed watcher also recognizes `switch` in the panel and pair [update directories](../../crates/device-paths/src/lib.rs). It compares the device and inode number and checks that `next/launcher` and `next/keep` exist as regular files. A copy of the script, a symbolic link, or a bundle merely sitting on disk does not enable automatic shutdown. The installer and collector use the same directory names.

When discharge is confirmed, the request is created automatically, without a button press. The [one-time key](../src/supervisor/shutdown.rs) is the same as for manual shutdown. A user request already submitted remains in effect. The collector stops PM2.5, saves history and the heating correction, checks SQLite integrity, and closes the database. The watcher waits for both programs to exit successfully. The [boot script](../scripts/appliance/appliance-guard.sh) checks the confirmation, rereads the history, flushes writes to disk, and checks the power source and fallback request again. If an adapter was connected in the meantime, the stock charging mode is selected. If the device is still discharging, it powers off. On a fallback request or unknown power state, no power-control command is issued and the normal emergency fallback applies.

On Mac, `cargo test --release --locked --offline supervisor::` and `sh ../tools/run.sh test appliance guard` are used for testing. They work with temporary directories and stub out the power commands. The test rig still needs to verify that the last data point is preserved and that startup recovers after a real shutdown.

On December 17 on Mac, both tests with an armed replacement reproduced the bug before the fix. After the fix, 13 power and shutdown checks passed under ARMv7 emulation. With two 9% samples two seconds apart, a shutdown request appeared for both update variants. In a separate check, an SQLite reader delayed the quarter-hour write. After the database was released and the collector exited, reopening confirmed the deferred point of 932 ppm and the last poll of 945 ppm with different timestamps. This is synthetic data. Build `dc5d6262` was not installed on the device.

## Test rig, December 17: power, supervision, and clock

At 12:40 MSK on commit `cab434a`, `make stand-runners` ran the independent polling scenario with a CPU quota of 0.70 and all 233 station tests under ARMv7 in Docker (QEMU `cortex-a7`, 4 cores, 220 MiB, no network). There were no failures, and one test was skipped intentionally. These tests close the test-rig parts of the plan items:

| Item | Tests |
|---|---|
| Shutdown at 9 % charge | `only_a_present_discharging_battery_below_ten_qualifies`, `low_charge_uses_the_clean_pair_exit_even_with_a_queued_panel_change`, `deferred_update_hook_keeps_low_charge_shutdown`, `battery_request_requires_the_live_ticket_and_never_replaces_the_ui` |
| Panel failure and fallback to stock startup | `frozen_panel_is_replaced_without_restarting_station`, `two_crashes_hand_back_after_checkpoint`, `killed_worker_releases_confirmed_display_without_authorizing_shutdown` |
| Shutdown cycle | `shutdown_requires_both_clean_exits_and_a_matching_checkpoint_ticket`, `supervised_shutdown_flushes_deferred_quarter_and_latest_sample_before_done`, `failed_checkpoint_never_acknowledges_shutdown` |
| Network without WAN and DHCP option 42 | `only_the_verified_appliance_client_requests_option_42`, `cold_start_without_ap_and_dhcp_outage_eventually_recover`, `dhcp_without_dns_finishes_on_the_second_host_and_returns_to_first_next_hour`, `resolver_rewrite_cannot_mix_networks_or_require_dns_for_a_lan_server` |
| RTC failure and date persistence | `manual_recovery_wins_and_reports_rtc_failure_separately`, `stuck_initial_date_allows_manual_or_automatic_recovery`, `offline_reboot_and_pending_dhcp_preserve_all_96_quarters`, `prolonged_outage_requires_confirmed_date_before_expiry` |
| Sensor delays and hangs | `stand_independent_runners_delays_hangs_and_quarter_boundary` with the device's CPU quota |

The test rig does not model hardware power, the bootloader, the RK816 RTC, or the sensors themselves. Booting after connecting the charger, returning to SnowApp on the device, the PM2.5 board register, physical S8 recovery, the TVOC baseline, and the K coefficient are verified only on the CGS1. Date retention after power removal was confirmed on the device with a cold start on December 17: the RK816 matched Linux.

## Network and settings

The [network thread](../src/supervisor/wifi.rs) handles wpa_supplicant and DHCP. The device can poll sensors without a network. On the first standalone boot, the visible profile from `/data/etc/wifi/wifi.conf` had the DISABLED flag. Enabling this profile in memory was enough to restore the connection. The password and network configuration on disk were not changed.

For subsequent boots, the script includes [saved network recovery](../scripts/appliance/appliance-wifi.sh). If there is no connection, it enables only an unambiguously matching disabled profile, once. It does not switch the active network and does not use SAVE_CONFIG. After the December 15 reboot, the device connected to the saved network on its own and obtained an address via DHCP. In the installed version, network scanning is available on the LCD. [Changing networks from standalone mode](NETWORK.md#changing-the-network-from-the-display) was tested in simulation.

Publishing via [local MQTT](NETWORK.md) is optional. The guard starts only the Local Air pair. Time, backlight, language, and PM2.5 enablement are stored in a separate profile, `/data/.local-air/display.json`.

The "Settings → PM2.5 sensor" item controls measurements without restarting the service. The collector checks the board, port access, and whether power can be safely removed. It publishes `pm25.ready` in the current session and opens ttyS2 after the user enables the sensor. While the sensor is active, supervision needs the `pm25.dirty` file for crash recovery. Do not delete this file manually. If startup fails, the next attempt happens after the switch is turned off and on again.

### PM2.5 restart

When enabled from the display, the panel increments `pm25_run` in the same file as `pm25_enabled`. An old profile without a run number is read as run 0. Changing brightness, language, and other settings does not restart the sensor. A UI reset restores the factory state with PM2.5 enabled. If the sensor was off, the reset increments the counter and starts a new session. A running session keeps its number.

The [collector](../src/live/particles.rs) checks the number after reading the UART. If the owner turned the sensor off and on again between two polls, the previous frame is discarded. Even if opening the port fails, a new number allows one more attempt. In the `/v1/state` response, the number is available in `sensors.pm25.pm25_run` while a request is active. While the response belongs to an old run, the panel does not show its value.

[History](../src/history/archive.rs) stores all channels from a single cycle. If the last poll before a quarter-hour boundary already recorded the shutdown, the PM2.5 chart leaves a gap. If the shutdown happened between polls and was first detected after the boundary, the last valid point before the boundary may be archived. Both cases were tested, as was a shutdown exactly at the boundary. Earlier stored points stay in place.

### PM2.5 night mode

On the "Settings → PM2.5 sensor" page, the "Measure at night" switch and the "Interval" row control the fan at night. The interval is chosen on a separate page: "Continuous", or every 15, 30, or 60 minutes. Turning the switch off writes `paused`, and the previous interval is kept in `pm25_night_last` and restored when the switch is turned on. Night is the same `from`–`to` window as the display night shutoff, in the `clock.offset_min` time zone. The window applies even if the display night shutoff is disabled. The "At night" row opens a page with a "Same time as display" switch. If the display night shutoff is disabled, a hint below it says the time still applies. Below that, the "Display auto-off" row shows the display time and opens its setting, and "Back" returns to this page. If the switch is turned off, `pm25_own_night: true` is saved and a separate `pm25_from`–`pm25_to` window applies, 23:00–07:00 by default. The time is chosen with the same wheel as for the display. The choice is stored in `pm25_night`:

| Value | At night |
| --- | --- |
| `continuous` | The sensor runs all the time, as before. An unknown value is read the same way. |
| `quarterly` | The sensor turns on 75 s before the interval boundary and turns off 15 s after it. The `pm25_night_minutes` interval is 15, 30, or 60 minutes in local time, and any other value is read as 15. At 15 minutes, history keeps a value for every quarter hour. At 30 and 60, there are gaps between points. The fan runs 90 s per interval. |
| `paused` | The sensor is off until the end of the window. History has a gap at night. |

The schedule in the [collector](../src/live/particles.rs) only decides whether a session is needed right now. Each night shutdown is the same full session as an owner shutdown: the `pm25.dirty` marker, power removal and reset, multiplexer restore, and marker removal. After a failure or power loss in any phase, the existing supervisor recovery applies. Until the clock is trusted, the window is undefined and the sensor runs continuously. A startup error, as before, stops attempts until the switch is turned off and on. The night pause and morning do not reset it, so a faulty port is not powered on every 15 minutes.

During a pause, `/v1/state` returns PM2.5 with `disabled` status, the previous `pm25_run`, and `pm25_paused: true`, and `/v1/settings` still reports `pm25_enabled: true`. The panel shows "Night pause".

### CO2 calibration and ABC

The "Settings → Sensor calibration → CO₂" page replaces the stock CO₂ reset. Both sensors use the same confirmation, cancellation and fresh-air checks.

**Sensirion SCD30** (experimental) requires both calibration attributes on the factory driver. At 240 s, the collector checks that the current reference is readable, writes 405 ppm via `scd30_set_recalibration` and checks `scd30_read_recalibration`. A mismatch allows up to two retries. An I/O error stops the operation. After another 60 s the collector checks the reference again. This follows the five-minute factory schedule and leaves automatic self-calibration unchanged.

**Senseair S8** uses Modbus. Per [TDE2067](https://senseair.jp/wp-content/uploads/2020/06/Modbus-on-S8-TDE2067.pdf), registers HR1 (acknowledgments), HR2 (commands), and HR32 (ABC period in hours, 0 means off) are used. The stock `CO2S8::restore` sends the same frames. The [frames](../src/sensors/s8.rs) were checked against those published in the tests.

Manual S8 calibration sets the current reading to 400 ppm. The panel shows a warning and, after confirmation, increments `co2_calibration_run` and sets `co2_calibrate: true` in `display.json`. The [service](../src/live/calibration.rs) in the CO₂ polling thread waits 240 s, like the stock firmware. During this time, the owner can cancel the request. The service then checks that the last reading is no older than 10 s and no higher than 1000 ppm, and otherwise refuses without writing. On S8, after the checks, it clears HR1, writes `0x7C06` to HR2, and after 6 s checks bit 5 in HR1. A request found in the profile when the collector starts is not executed again. A settings reset keeps the calibration number.

The S8 ABC switch writes `co2_abc` to the profile. The collector reads HR32 once at startup. If the owner's choice differs from the sensor, it writes 0 or 180 h and reads the register again. HR32 is stored in EEPROM, so the write happens only on a mismatch and is not retried after an error. Without `co2_abc`, the sensor keeps its own setting.

Progress is published in `/v1/state` as `co2_service`: `phase` (`idle`, `waiting`, `applying`, `finished`, `failed`), `run`, `reference_ppm`, `duration_ms`, `remaining_ms`, `error`, and `abc_hours`. Calibration writes happen only in standalone mode. In development mode, the profile is not read. Writing has not yet been tested on the device.

### TVOC reset

The "Settings → Sensor calibration → tVOC" page replicates the stock `TVOCRunner::restoreSensor` ([analysis](LIFECYCLE.md#channel-preparation)). After confirmation, the panel increments `tvoc_reset_run` in `display.json`. The [collector](../src/live/voc.rs) compares the number with the last completed one, stored in the archive under the `tvoc_reset_run` key. For a new number, it deletes the saved baseline, then writes the number and starts a 14,400 s initialization. After 900 s, the TVOC thread repeats `iaq_init`, and the result is only logged. When the countdown ends, the collector reads the new baseline from `iaq_baseline` and saves it, retrying in an hour on failure.

A profile without this field is read as number 0. The first number after installation and a number lower than the completed one (lost panel settings) are only recorded. A collector restart neither repeats nor loses a reset: if a failure occurs between deleting the baseline and writing the number, a full initialization still runs after startup without a baseline. The completed number is published in `/v1/state` as `tvoc_reset_run`. While the panel number is higher, the button shows "Initializing sensor", and then the normal TVOC warm-up countdown closes the page. The reset runs only in standalone mode. A settings reset keeps the number. The reset has not yet been tested on the device.

## Build and first installation

Follow [the USB installation guide](../../INSTALL.md) for a stock device. It covers the browser wizard, building the CLI with `make installer`, a one-boot trial, confirmation and rollback.

## On-device verification

On December 19, 2026, a previously modified CGS1 restarted with the factory SnowApp (`a3901653`) and factory recovery script (`c38d532b`). The installed development pair was `dbc7f6c9` / `42b8877c`. A changed Linux boot ID confirmed the restart. During startup, the active script matched the factory copy. At 48 seconds of uptime the guard reported cycle 20, `session=ready`, `keep=yes` and `next=appliance`. The active script was again a hard link to the launcher (`31f8c2ad`). Both counters advanced to 25, Mali was active and SnowApp was idle. The startup comparison verified the profiles and all 358 saved quarter-hour samples. This test covered persistent startup on an existing installation. First installation and rollback on an untouched CGS1 remain unverified.

On December 15 at about 21:01 MSK, after a Linux reboot on external power, two local-air processes and one air-display process were running. At 13.24 s after kernel start, the station had completed three cycles and the panel had confirmed the first output. DRM 720×720 and both input devices were active. The owner confirmed that readings were visible and charts worked. After temperature and humidity initialized, a checkpoint appeared on the 20th cycle. All 14 earlier quarters and the 24 h and 30-day history were verified. After connecting to the saved network, supervision obtained DHCP and the dashboard process updated its state.

At 21:05 the mode was pinned. The start.sh retrieved from the device matched the prepared script byte for byte. SHA-256 of the standalone file is `bf94f1dd7310c4de6563f6b2747668316e18873a09bf875d5678bc5b5a29531f`, and of the previous file is `c5fb99932f7095604278fd0634f3597f3678cff841ae8433438164a3ffd69a70`. Test files on the Mac are in the private `recordings/appliance-KzHl6E/` directory. Do not publish network data or backups.

At 21:13:07, TVOC switched to its operating state on cycle 361. At 21:15, the first full quarter of standalone operation was added with four values: 1002 ppm CO₂, 25.3 °C, 33.4 % humidity, 962.16 ppb TVOC. All 14 previous quarters were preserved in SQLite. Both database copies passed integrity_check, and the last record matched the 24-hour chart. Across 45 checks from cycle 145 to cycle 419, there were no sensor errors, Wi-Fi disconnects, process changes, or MQTT connections. On cycle 425, a repeat check confirmed an active panel, DHCP, and four working channels. [Resource usage on the screensaver](../../panel/docs/COMPARE.md#standalone-mode-on-the-first-generation-cgs1) was measured without a restart.

Still outstanding are full power removal, recovery from a hang on a real LCD, long-term observation without USB, and traffic monitoring at the gateway. Process state on the device alone does not prove the absence of outgoing network requests over the entire period.

### December 15, 2026 update

The [one-time migration](../../tools/appliance/src/upgrade.rs) from bundle `bb57d20a` to `c5eb1ea2` has been completed. Do not repeat it on the upgraded monitor. The previous bundle was saved to `/data/.local-air/upgrade-01/previous`, and all four checksums matched. It was then included in the archive of the first two upgrades. Startup confirmed automatic Wi-Fi connection, DHCP, and reinstallation of autonomous startup after 20 confirmed polls. Status after boot: `next=appliance`, `keep=yes`, `session=ready`.

The owner enabled PM2.5 on the display. At 22:15, a record appeared with 9.93 µg/m³, 1133 ppm CO₂, 26.1 °C, and 33.4 % humidity. TVOC was still warming up. A SQLite check confirmed integrity and that all 18 previous quarter-hours matched.

At 22:16–22:17, panel `base → a4fb2ae0 → base → a4fb2ae0` was swapped in. The panel PIDs changed from 283 to 2150, then to 2709 and 3247. Collector 277 kept running with ttyS0 and ttyS2. The PM2.5 poll counter grew without errors, and the TVOC warm-up time decreased. All 19 quarter-hours were preserved after the panel swap. The trial version fixes the label during PM2.5 startup and the hash check in the new startup script. After a reboot, the base panel with the previous labels will return.

At 22:23:03, on cycle 361, TVOC moved from preparation to operating state. At 22:27, `upgrade-02` was prepared for display `a4fb2ae0`. The switchover script, manifest, and startup script were uploaded, 10,385 bytes in total. Free space is 16,520 KiB and 30 file entries. State after preparation: `staged=yes` and `next=appliance`, and the previous startup file hash was preserved. Applying the new bundle at boot has not yet been tested on the monitor.

At 22:30, all five channels were recorded in the same quarter-hour for the first time since the panel swap. The observation was made at 22:29:58.790 MSK. SQLite stored CO₂ 1191 ppm, temperature 25.9 °C, humidity 37.3 %, TVOC 1134.05 ppb, and PM2.5 40.68 µg/m³. All 19 previous points remained unchanged. During the observation interval from 22:28:02 to 22:30:09, the poll counters grew without errors or process changes. The [check of both charts](STATION.md#checking-charts-against-the-device-database) passed before and after the write.

### Archive of the previous dashboard upgrade

Due to a shortage of free file entries, the old backup directory was packed into `/data/.cgs1-ha/cache-Dc9uAh.tar`. The copy on the Mac is at `station/recordings/upgrade-olGXv9/cache-Dc9uAh.tar`. The SHA-256 of both copies is `299352c1e29cacadb429463fb2e9e4c0cf0c337a9c9a3bfe7732cff6e67707d3`. The active dashboard files were preserved. To restore the directory, verify the hash, free space, and the availability of 50 free file entries. From `/data/.cgs1-ha`, run `test ! -e cache-Dc9uAh && test ! -L cache-Dc9uAh && tar -xf cache-Dc9uAh.tar`. This only unpacks the backup.

### Trial panel, December 16, 2026

At about 00:03 MSK, trial `fc9b4c23` was installed on the CGS1. The user confirmed the overall background and the movement of the highlight when switching the CO₂ history period on the LCD. After the digit key color was fixed, transition `fc9b4c23 → a4fb2ae0 → 74dedf0a` was performed from 00:08 to 00:09. The inactive `fc9b4c23` was removed from the trial slot after a byte-for-byte comparison with the copy on the Mac. The file match was reconfirmed by SHA-256 before removal.

27 frames were checked on the Mac and ARM with identical input data. For the broker IP, password, and offset keypads, the frames matched byte for byte. In the main CO₂ card, three color channels differed by one. Supervisor PID 272 and collector PID 277 were preserved. Polling advanced from cycle 3365 to 3545, and TVOC kept its operating status. Both history samples matched SQLite, and the database holds 26 quarter-hours. MQTT and PM2.5 are off, and the Wi-Fi connection was preserved. The installed supervisor has no `wifi.lock`, and only network scanning is available.

The full SHA-256 of the trial panel is `74dedf0aa34f393525a4f3d7a1ca5771f202769df8b9af019c19daa5115fc0c2`. To compare the active version with a current build, run `make firmware` at the project root and then run the following command from `station`.

```sh
sh ../tools/run.sh appliance-panel check --display ../panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display
```

Autostart was not changed. Later, version `a4fb2ae0` was packaged together with `upgrade-02`. Until the upgrade is scheduled, the next boot uses the base `a3c21859`.
