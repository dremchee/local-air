# CGS1 tools for Mac

Run the commands below from the project root. You need Rust, Cargo and a shell that supports `sh`. All Rust packages share the [workspace lockfile](../Cargo.lock) and root `target/` directory. The ARM builds for [panel](../panel/README.md) and [station](../station/README.md) use their respective target triples.

## First run

If your Cargo cache is empty, fetch the dependencies on the first run. You can then build the tools offline.

~~~sh
sh tools/run.sh fetch
make paths
make tools-check
~~~

You can run these checks without a connected CGS1. The following examples show how to test individual packages and filter tests by name.

~~~sh
sh tools/run.sh test appliance staging
sh tools/run.sh test telemetry history
sh tools/run.sh test forecast
cargo clippy -p cgs1-appliance -p cgs1-diagnostics -p cgs1-display-tools -p cgs1-forecast -p telemetry --all-targets --locked --offline -- -D warnings
~~~

The [security report](SECURITY.md) covers backup verification, input restrictions and changes to the package build process. For rollback, run the installer as the user who created the backup.

## Finding a command

Use **sh tools/run.sh COMMAND ARGUMENTS**. From the panel or station directory, use **sh ../tools/run.sh**. Relative paths in arguments resolve from your current directory. USB commands require adb. The device’s built-in adbd cannot handle a STAT request for a missing path or a symbolic link. As a result, `adb push` to a new filename and `adb pull` on a symbolic link both fail with “failed to read stat response”. Transfer files to an existing directory (`adb push FILE /tmp/dir/`) or to a file you created in advance with `mktemp`. All commands in tools follow this pattern.

| Task | Commands | Implementation |
| --- | --- | --- |
| Show paths, check a binary’s path marker or substitute paths in a template | paths show, paths ROOT, paths check, paths render | [device-paths](../platform/device-paths/src/bin/paths.rs) |
| Check status, verify, install, switch panels or roll back | appliance, appliance-panel, appliance-promote, appliance-upgrade | [appliance](appliance/src/main.rs) |
| Inspect logs, memory and history or collect measurements | appliance-logs, appliance-metrics, appliance-history, measure-appliance, measure-scanout | [telemetry](telemetry/src/main.rs) |
| Check sensors, compare with stock firmware, test power management or verify that the display returns | compare-live, check-compare-live, check-battery, check-pm25-guard, check-shutdown, check-display-return | [diagnostics](diagnostics/src/main.rs) |
| Test MQTT, Home Assistant and network loss | check-mqtt, check-stream, check-offline, ha-probe | [diagnostics/mqtt](diagnostics/src/mqtt/mod.rs) |
| Prepare assets and compare frames | assets, preview-resets, compare-screen, compare-arm | [display](display/src/main.rs) |
| Render the site's touchscreen stills and clips from [screens.toml](../site/screens.toml) | screens [SCENE] | [tour](../panel/tools/desktop/src/tour.rs) |
| Get a forecast, search for a city or check rendering | weather, serve-device, check-forecast | [forecast](forecast/src/main.rs) |

**check-forecast** takes the path to the panel executable and tests the forecast with sample data from a local HTTP server.

Use the [make targets](../Makefile) for routine work. Before writing to the device, read the [installation and rollback instructions](../station/docs/APPLIANCE.md) and the [trial boot procedure](../station/docs/BOOT.md). The tools and both device applications share the same [device path configuration](../README.md#paths-on-the-cgs1).

Run the [MQTT and Home Assistant checks](../station/docs/MQTT.md) separately in Docker. To check a saved JSON file without starting containers, use **sh tools/run.sh ha-probe on < states.json**. The on, off and observe modes specify which readings to expect from the simulator or recording.

## Verifying history after restarting with the same pair

Wait until the history contains at least one quarter-hour sample, then save a snapshot on your Mac before shutting down normally. Leave the settings unchanged until the check is complete.

~~~sh
snapshot="restart-$(date +%Y%m%d-%H%M%S).json"
sh tools/run.sh appliance-history --before-restart "$snapshot"
~~~

Once the device starts and readings appear, run the first command in the same shell. Wait for a new quarter-hour sample after startup before running the second command. The latest sample must contain at least one measurement. A zero counts. The device stores rows with all values missing, but those rows cannot confirm that measurements have resumed.

~~~sh
sh tools/run.sh appliance-history --startup "$snapshot"
sh tools/run.sh appliance-history --after "$snapshot"
~~~

These commands do not control power. A new boot ID confirms a restart. To verify a full shutdown, observe it separately.

The check verifies the installed pair’s manifest and launcher, persistent autostart, the base panel, the RK816 clock, the station’s trusted time, PM2.5, TVOC warm-up and baseline, and the saved quarter-hour samples. It also compares API data with SQLite. For the display, weather and MQTT settings, the snapshot contains only file checksums. The check also covers the legacy weather address in `forecast.addr`. Keep the snapshot local because it contains measurement history.

Both commands detect the snapshot type automatically. When [updating the pair](../station/docs/STATION.md#history-preservation-during-updates), continue to use `--before FILE --bundle DIR`.

### Verifying that a trial panel becomes permanent

If `make status` shows `next=promotion` and the tested panel is still running from RAM, specify its local ARM binary when taking the snapshot. This command leaves the next boot selection unchanged.

~~~sh
snapshot="promotion-$(date +%Y%m%d-%H%M%S).json"
sh tools/run.sh appliance-history --before-restart "$snapshot" \
  --display target/armv7-unknown-linux-gnueabihf/release/air-display
~~~

For the first snapshot, the checksums of the panel binary on your computer, the running panel and the file in `next` must match.

If you then run a different panel from RAM and new samples appear in the history, refresh the snapshot on your computer before shutdown. If you opened a new shell, set `snapshot` to the path of the first snapshot.

~~~sh
fresh="promotion-$(date +%Y%m%d-%H%M%S).json"
sh tools/run.sh appliance-history --before-restart "$fresh" \
  --refresh-promotion "$snapshot" && snapshot="$fresh"
~~~

The check verifies the startup script, both bundles on flash, the profiles, the TVOC baseline and the saved quarter-hour samples again. It requires the same boot ID. The original snapshot stays in place. The panel running from RAM can differ from the one selected for the next boot. The display and collector keep running throughout the check.

After boot, run the same `--startup` and `--after` commands as above with the latest successful snapshot. The check requires the selected bundle to be active, the old one to remain in `previous` and the settings and history to be intact. For a regular restart with the same panel, use `--before-restart` without additional options.

On December 17 at 00:16 MSK, we verified the selected panel `2f610062` on a CGS1 running panel `2f3e35d7` from RAM. All 121 quarter-hour samples from the previous snapshot remained, with two new samples through 00:15. All 123 rows matched the ISO export. When we changed the checksum of the selected panel in a test copy, the utility refused to create a new file. Both post-boot checks rejected the old boot ID. This trial did not include a full shutdown.
