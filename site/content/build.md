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

The firmware includes one display application for Mali-400. It uses the system glibc and loads `/usr/lib/libMali.so` from the monitor. The collector uses static musl. The `device-assets` feature loads screensaver graphics, the chart background and fonts from the CGS1. Keep SnowApp and its fonts installed.

| Output | Path |
| --- | --- |
| ARM collector | `station/target/portable/armv7-unknown-linux-musleabihf/release/air-service` |
| Mali display | `panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display` |

A new USB installation places both programs in `/data/.local-air/appliance/` under the filenames shown above. A Wi-Fi update preserves the names in the installed manifest, including `local-air` and `air-display` on devices provisioned through v0.2.5.

Use this ARM pair for [signing an update](./signing). Only for terminal maintenance, `make installer` additionally builds `tools/target/release/local-air` and requires host ADB at runtime.

## Check a clean checkout {#checks}

The checks use offline Cargo commands. Populate each dependency cache once while online.

```sh
sh tools/run.sh fetch
for dir in station panel crates/air-offsets crates/air-ui crates/device-assets crates/mqtt-profile; do
  cargo fetch --locked --manifest-path "$dir/Cargo.toml"
done
```

Without the private display assets you can still check the web sources, test the host tools and collector, and compile both ARM programs.

```sh
make web-check
make tools-check
(cd station && cargo test --offline --locked)
make firmware
```

For the complete suite, restore your own local fonts and images in `panel/private`. Run `make check` for shell checks, Rust tests, ARM target checks and web checks. A missing private directory causes the panel tests to fail. GPU tests and the Mali build run by default. Add `STAND=1` for the Docker simulation. These checks do not measure performance on a physical CGS1.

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
