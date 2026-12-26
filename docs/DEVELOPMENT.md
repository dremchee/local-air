# Development

How to build, test and preview Local Air on a Mac. For what Local Air is and how it differs from the stock firmware, start with the [README](../README.md).

## Building

Use `make firmware` for the two ARM programs, `make source` for the source archive or `make package` for the CGS1 payload and source archive. Packaging requires `rustup component add rust-docs`. See [release checks](RELEASE.md).

To build from a fresh clone, follow the [installer build instructions](../INSTALL.md#building-from-source). The panel loads [system fonts](../panel/assets/fonts/README.md) from the CGS1 and embeds the same [pre-rendered textures](../panel/assets/savers/README.md#build-time-rasterization) as the Mac preview. The Mac preview and the panel tests use the open fonts and graphics in `panel/assets/` and need nothing from `panel/private/`. The repository excludes backups, device recordings and the separate Home Assistant QML dashboard (`dashboard/`).

New USB installations use `air-service` and `air-display`. Wi-Fi updates keep the filenames required by the installed launcher. On devices provisioned through v0.2.5 these are `local-air` and `air-display`. The desktop USB installer is still called `local-air`.

### Release and development firmware

Run these commands from the project root to compare two ARM builds with the same firmware profile and artwork.

```sh
make firmware
make firmware-full
sh tools/tests/compact.sh
```

`make firmware` enables `compact-firmware` for both Linux ARM programs. USB installation and release packaging use this pair. For previews, benchmarks, hardware probes and temporary USB trials, run `make firmware-full`. It writes both programs under `target/firmware-full/` so they cannot overwrite the release binaries. Host builds keep the development commands.

The compact display drops preview and profiling commands, development sessions, trial screenshots and the temporary page trace. It keeps `--scanout`, the installed panel heartbeat and settings recovery. The compact service drops simulation, sensor probes and development handoffs. It keeps station setup, the collector, history, archive recovery and the PM2.5 shutdown guard. The owner can still enable the diagnostic journal from the display and download it from the web panel.

The [comparison script](../tools/tests/compact.sh) checks command and report markers in the binaries, builds a temporary WebUSB plan and reports byte counts. On a CGS1, both compact executables also reported the expected layout from tmpfs. The display read the live scanout and rejected development commands. The service rejected simulation. Boot, OTA and live collection with this pair still need an installation test.

### History and backups

Only the ARM collector links SQLite. The display requests charts over the existing local HTTP API. For [backups](OTA.md#backup), it starts the installed service with `--archive-v1` and passes a private socket. This also works during startup recovery before HTTP is available. USB, OTA and rollback still use the same pair of executables. Update both together. A trial display paired with an older service cannot export or restore history.

Host previews and tests can open temporary archives directly. Verify both the process boundary and the recovery sequence with these commands.

```sh
cargo test --locked --offline -p archive-backup --features storage
cargo test --locked --offline -p air-display --features reset-sim --lib services::backup
```

The [channel tests](../services/archive-backup/src/channel/tests.rs) passed on the Mac and in CGS1 RAM. They transfer a full month between processes, check duplicate imports and cleanup, and interrupt requests. To repeat on hardware, run `cd station && sh scripts/arm-cargo.sh test --locked --offline -p archive-backup --features storage --lib --release --no-run`. Copy the reported test executable to a private directory on the CGS1 tmpfs, set `TMPDIR` to that directory, run the executable with `--test-threads=1`, then remove the executable and directory. The test uses a synthetic database. Full LCD confirmation and boot recovery still need an installed pair.

### Project layout

The [documentation site](../site/README.md) uses VitePress. Run `npm ci --prefix site` followed by `npm run dev --prefix site`.

| Directory | Purpose |
| --- | --- |
| [panel](../panel/README.md) | Device display, [web interface](../panel/docs/WEB.md) and Mac preview. Builds `air-display` |
| [station](../station/README.md) | Sensors, SQLite history, local API, MQTT and device control. Builds `air-service` |
| [core](../core/) | Rust libraries for the [sensor registry](../core/sensors/) described in [SENSORS.md](SENSORS.md) and the [sensor offsets](../core/offsets/) |
| [platform](../platform/) | Rust libraries for the [device paths](../platform/device-paths/) and a [stock resource reader](../platform/device-assets/) for reference comparisons |
| [services](../services/) | Rust libraries for the [Wi-Fi driver](../services/wifi/) and the [MQTT profile](../services/mqtt-profile/) |
| [interface](../interface/) | The [LCD UI kit](../interface/ui/) |
| [crates](../crates/) | Rust libraries for [temporary files](../crates/files/), the [debug journal](../crates/journal/) and [forecasts](../crates/forecast-model/) |
| [tools](../tools/README.md) | Rust utilities for maintenance, diagnostics and previews on a Mac |

## Working on a Mac

Run `make help` from the root of `Qingping CGS1`. All Rust packages belong to the root Cargo workspace and share its lockfile and target directory. Fetch dependencies with `cargo fetch --locked` and install the web panel dependencies with `npm ci --prefix panel`.

Use package checks and focused tests during development:

```sh
cargo xtask check air-display
cargo xtask test air-service history::
cargo test --offline --locked -p air-display --lib app::settings
cargo test --offline --locked -p air-sensors
```

`cargo xtask check` and `cargo xtask test` default to both main application packages. `make check` runs the full host test suite, shell checks and web checks. It uses [nextest](https://nexte.st/docs/installation/pre-built-binaries/) when installed, with the two longest integration tests [prioritized](../.config/nextest.toml), and falls back to `cargo test` otherwise. Doctests run separately with Cargo. `make check-all` additionally checks the two ARM targets, and `make check-all STAND=1` includes the Docker test environment. `make firmware` builds the optimized installable ARM pair using the `firmware` profile. The desktop preview and normal host builds reuse `target/release`. USB trial builds use the ARM release profile for faster iteration, and the LCD experiment uses its own profile. The dev profile uses reduced debug information and retains incremental build artifacts between runs.

Run `make emulator` to work on the screens: the [simulator](https://dremchee.github.io/local-air/simulator) is built again and restarted after every save. Run `make preview` to open the same window once. Choose **Device → Monitor over USB → Connect** for live readings, or run `make preview-usb` for the display alone. See the [preview guide](../panel/README.md#interactive-preview-on-mac) for shortcuts and add-on management. Run `make web-preview` to start the local test web server. Run `make web-check` for formatting, lint and type checks of the web panel.

### Virtual CGS1 in Docker

Run `make stand` to open a 720 × 720 window on your Mac. A single ARMv7 container runs `air-service --simulate`, SQLite and a [virtual panel](../panel/examples/stand.rs) that uses the same egui renderer as the device. The Mac displays rendered frames and sends touch events. Click and drag to swipe. Press Space to open the flip clock with sensor readings and Esc to return to the home screen. When you close the window, the script removes the container and its history. The container has no access to USB or external networks.

You need the [ARM build tools](../INSTALL.md#building-from-source), assets in `panel/private/`, a local Docker installation with `linux/arm/v7` support and four available CPUs. This setup has been tested with OrbStack. Docker downloads `busybox:1.37` on the first run. Cargo runs offline. Populate its cache with `cargo fetch --locked` from the project root.

```sh
make stand
make stand SPEED=60                         # advance the clock one minute per second
make stand SCENARIO=faults                  # cycle through sensor failures
make stand SCENARIO=cold SPEED=120          # accelerate sensor warm-up
make stand-check                            # run checks without a window or USB
make stand-check MEMORY=128m CPUS=2 CPUSET=0-1
make stand-perf                             # measure frame times and differences from the CGS1
make stand-calibrate                        # find a CPU quota for this Mac
make stand CPUS=4                           # use the original four-CPU mode
```

[Scenarios](../station/docs/SIMULATION.md) simulate CO₂, PM2.5, TVOC, temperature and humidity. The default is `warm`. Other options are `cold`, `restart`, `faults`, `power`, `reset` and `day`. Set `SPEED` from 1 to 120 to speed up time for the station and clock. Gestures and animations run in real time. History starts with an empty database. The first interval takes 15 simulated minutes.

The [startup script](../panel/scripts/stand.sh) sets resource limits based on [measurements from the CGS1](../HARDWARE.md). Linux sees about 220 MiB of the 256 MiB of physical RAM. This sets the total container limit (`MEMORY=220m`), with swap disabled. Based on the space available on the test device, `/tmp` can use up to 110 MiB and `/data` up to 21 MiB. Both directories use tmpfs and draw from the same memory pool as data is written. At startup, the script prints the cgroup limits and a command for monitoring resource use. On exit, it reports peak memory usage in bytes.

#### CPU calibration

QEMU emulates a Cortex-A7. The container can run on four virtual CPUs (`CPUSET=0-3`). By default, all panel and station threads share a quota of 2.8 ms every 4 ms (`CPUS=0.70`), equivalent to 70% of one CPU. A short [Docker quota period](https://docs.docker.com/engine/containers/resource_constraints/#cpu) reduces pauses when the container uses up its budget. Quotas below 0.25 use a 100 ms period.

Run `make stand-calibrate` to compare six quotas against [measurements from the CGS1](../panel/docs/COMPARE.md). Eight scenarios cover scrolling in both directions through settings and cities, plus minute and day changes on two clock designs. The score is the mean absolute percentage deviation from the device across all 16 p50 and p95 values. Lower scores indicate a closer match. The command prints a recommended launch command and leaves your settings unchanged. When comparing builds, use the same quota and keep the load on your Mac similar.

In the first run on an M1 Pro with OrbStack, a quota of 0.70 gave the closest match. Scrolling matched the device more closely than the clocks did. Run `make stand-perf` to see the difference for each scenario. A negative value means the virtual panel rendered the frame faster. The simulation omits RK3128 clock speeds, NAND performance, background firmware services and DRM output to the physical LCD. To evaluate smoothness on the device, use the [CGS1 measurements](../panel/docs/COMPARE.md).

### Screens for the site

The touchscreen tour on the site uses stills and clips rendered on the Mac. To refresh them after an interface change, run:

```sh
make screens
```

The script builds the offline demo and replays the scenes in [screens.toml](../site/screens.toml). It writes `cgs1-NAME.png` for each `snap` step, and `cgs1-NAME.mp4` and `cgs1-NAME.gif` for each `record` … `stop` section, to `site/content/public/screens`. A full run takes under a minute and needs ffmpeg. To render only some scenes, add part of their name, for example `make screens SCENE=legend`. The same command is `sh tools/run.sh screens [SCENE]`.

Each scene starts from a fresh demo. A step taps, swipes, drags, waits, opens a settings tile by name, changes the transition effect or moves the clock. The full list is at the top of [tour.rs](../panel/tools/desktop/src/tour.rs). The `[demo]` table replaces the flat simulated readings with a daily cycle and can leave gaps in the 24-hour chart. Captions that quote values or times on the pages need updating when these change.

To add a screen, add a scene or a `snap` step, run the tour with the scene's name and check the result in `site/content/public/screens`. To find coordinates, snap the page first: the images are 720 × 720 LCD pixels.

## Paths on the CGS1

Run `make paths` to list the directories from [device.toml](../device.toml). Cargo and the Mac scripts use a [shared loader](../platform/device-paths/layout.rs). Rust reads the configuration at build time. The programs and startup scripts on the CGS1 already contain the paths.

The current installation defaults to `/data/.local-air`. For a **new installation**, you can create a separate file such as `device-cgs1.toml`.

```toml
[paths]
root = "/data/cgs1"
bin = "bin"
config = "config"
data = "data"
updates = "updates"
```

`root` specifies a dedicated directory directly under `/data`. The remaining values name subdirectories. For profiles (`config`), SQLite history (`data`) and updates (`updates`), a dot means the root directory itself. The `bin` directory holds both executables, the startup handler and the manifest. Binary names, stock firmware service paths and MQTT topics stay the same.

```sh
export CGS1_DEVICE_CONFIG="$PWD/device-cgs1.toml"
make paths
(cd station && sh scripts/arm-cargo.sh build --release --offline --locked --bin air-service)
(cd panel && sh scripts/arm-cargo.sh build --release --offline --locked --bin air-display)
unset CGS1_DEVICE_CONFIG
```

Use the same absolute configuration file path for both builds and the management scripts. Run either executable with `--device-layout` to check its paths. Before uploading a new pair, the scripts check the path marker. Older builds without a marker remain available for rollback.

Editing the TOML file leaves history, passwords, keys, settings and the installed CGS1’s startup behavior unchanged. Moving an existing installation requires a separate migration and a verified backup. Update scripts for previous releases remain tied to those releases’ checksums.

## Editors

For Rust development, open `Qingping CGS1`, `panel` or `station` as the project folder. On save, Zed and VS Code use rustfmt for Rust formatting and rust-analyzer to check the active package. All packages share the same [Rust version](../rust-toolchain.toml).

The web panel uses Oxfmt, Oxlint and vue-tsc. The [development guide](../panel/docs/WEB.md#how-the-interface-works) covers running Vite, building the panel and configuring your editor.

## Scripts

`make` brings together commands for both applications. The `sh` scripts manage builds and launches, including on the device. On a Mac, the [Rust utilities](../tools/README.md) check device status over ADB, compare JSON with SQLite history and serve local weather forecasts. Run `make tools-check` to test them locally without a device.

When cross-compiling for ARM on a Mac, [panel](../panel/scripts/arm-cargo.sh) and [station](../station/scripts/arm-cargo.sh) use `zig cc` and `zig ar` for the native HTTPS and SQLite dependencies respectively. Set `ZIG` to specify the path to Zig. If the variable is unset, both builds look for Zig in PATH and at `station/target/cross-tools/ziglang/zig`. Keep `station/target/cross-tools` when clearing the cache.
