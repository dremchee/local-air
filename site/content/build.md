---
title: Build from source
description: Build the ARM programs for the CGS1 and prepare a release.
---

# Build Local Air from source

Build the collector and the Mali-400 touchscreen application for the CGS1. Users can [install in the browser](./install#browser).

## Prepare a Mac {#prepare-a-mac}

Install Make, Rust through rustup and Zig **0.14.1**. Put `zig` on your PATH or set `ZIG` to the absolute path of its executable. For a full checkout use Node.js 24 with npm. You can build without connecting the monitor.

Run commands from the directory containing `device.toml` and `rust-toolchain.toml`. The latter selects Rust **1.99.1**. Allow network access for the initial toolchain and dependency downloads.

### Full checkout {#full-checkout}

Clone the [Local Air repository](https://github.com/dremchee/local-air) and run these commands from its root directory.

```sh
rustup target add armv7-unknown-linux-musleabihf armv7-unknown-linux-gnueabihf
npm ci --prefix panel
make firmware
```

Cargo invokes Vite in a separate output directory for each build. Only the generated `index.html`, `app.js` and `style.css` enter the display binary from the web project.

### Standalone source archive {#standalone-source-archive}

Start beside the downloaded archive. Its Makefile enables `CGS_WEB_PREBUILT=1` and uses the supplied `panel/dist`. This route needs no Node.js for an unchanged build.

```sh
tar -xzf local-air-source.tar.gz
cd local-air
rustup target add armv7-unknown-linux-musleabihf armv7-unknown-linux-gnueabihf
make firmware
```

The standalone archive includes the firmware build. For a new web panel, run `npm ci --prefix panel` and `make firmware CGS_WEB_PREBUILT=0`.

## Display and sensor collector {#renderer}

The firmware includes one display application for Mali-400. It uses the system glibc and loads `/usr/lib/libMali.so` from the monitor. The collector uses static musl. By default, the build converts SVG artwork into compressed textures for the display. The CGS1 unpacks each texture when it needs it. The `device-assets` feature loads Roboto and DIN Condensed from the CGS1. If the DIN file is missing or fails verification, Roboto also displays the digits. Keep SnowApp for recovery and the system fonts for the display.

| Output | Path |
| --- | --- |
| ARM collector | `target/armv7-unknown-linux-musleabihf/firmware/air-service` |
| Mali display | `target/armv7-unknown-linux-gnueabihf/firmware/air-display` |

`make firmware` builds the compact release for USB installation and Wi-Fi updates. For previews, profiling and hardware tests, run `make firmware-full`. The development binaries go in `target/firmware-full/`.

Only `air-service` includes SQLite. The touchscreen asks the service for measurement history when exporting or restoring a backup. Update both programs together.

A new USB installation places both programs in `/data/.local-air/appliance/` under the filenames shown above. A Wi-Fi update preserves the names in the installed manifest, including `local-air` and `air-display` on devices provisioned through v0.2.5.

Use this ARM pair for [signing an update](./signing). Only for terminal maintenance, `make installer` additionally builds `target/release/local-air` and requires host ADB at runtime.

## Check a clean checkout {#checks}

The Rust packages share one Cargo workspace, lockfile and build directory. Fetch dependencies once while online, then use offline checks for the packages you change.

```sh
cargo fetch --locked
cargo xtask check air-display
cargo xtask test air-service history::
make web-check
```

Run `make check` for host tests and shell and web checks. Run `make check-all` to also check ARM targets, or `make check-all STAND=1` to include Docker simulation. Use `make firmware` to build the installable pair. Physical-device performance is measured separately.

## Develop the web panel {#develop-the-web-panel}

With private assets available, start `make web-preview` in one terminal. Open [the local demo](http://127.0.0.1:18080) with username and password `root`. It uses simulated readings, a temporary profile and simulated confirmations.

In another terminal run `make web-dev`. Open [Vite](http://127.0.0.1:5173) for live edits. Its `/api/` requests go to the demo on port 18080. The Vite server alone can serve the frontend, but requests need the demo running.

Use `make web-check` for Oxfmt, Oxlint and Vue type checks. Run `make web-build` to inspect the production files in `panel/dist`.

## Prepare a distribution {#prepare-a-distribution}

- `make source` rebuilds the web panel and exports selected sources, locked dependency lists, notices and web files to `tools/target/local-air-source.tar.gz`. Keep backups, recordings and private assets out of distributions.
- Run `rustup component add rust-docs` and `make package`. The output under `tools/target/cgs1/` includes the ARM programs, the WebUSB plan, license notices and checksums.
- Review third-party notices and redistribution permissions before publishing.

## Build the documentation {#build-the-documentation}

VitePress has its own dependencies and output. The test command exercises browser USB backup with simulated packets.

```sh
npm ci --prefix site
npm test --prefix site
npm run build --prefix site
npm run preview --prefix site
```

Use `npm run dev --prefix site` for live editing. Publish `site/.vitepress/dist`. For a subdirectory build run `SITE_BASE=/local-air/ npm run build --prefix site`. Include both slashes. See the [reference](./reference) for project details.
