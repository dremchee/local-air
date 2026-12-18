---
title: Build from source
description: Build a USB installer for the CGS1 on macOS, choose the renderer, run offline checks and prepare source and release archives.
---

# Build Local Air from source

The build produces one installer for your computer. It contains two ARM programs for the CGS1. The collector reads sensors and stores history. The display application runs the touchscreen and serves the web panel. See [how Local Air compares with stock](./compare) before choosing a build.

## Prepare a Mac {#prepare-a-mac}

Install Make, Rust through rustup and Zig **0.14.1**. Put `zig` on your PATH or set `ZIG` to the absolute path of its executable. For a full checkout use Node.js 24 with npm. You can build without connecting the monitor. Install ADB before the [USB installation](./install).

Run commands from the directory containing `device.toml` and `rust-toolchain.toml`. The latter selects Rust **1.99.1**. Allow network access for the initial toolchain and dependency downloads.

### Full checkout {#full-checkout}

Clone the [Local Air repository](https://github.com/dremchee/local-qp-cgs1) and run these commands from its root directory.

```sh
rustup target add armv7-unknown-linux-musleabihf
npm ci --prefix panel
make installer
```

Cargo invokes Vite in a separate output directory for each build. Only the generated `index.html`, `app.js` and `style.css` enter the display binary from the web project.

### Standalone source archive {#standalone-source-archive}

Start beside the downloaded archive. Its Makefile enables `CGS_WEB_PREBUILT=1` and uses the supplied `panel/dist`. This route needs no Node.js for an unchanged build.

```sh
tar -xzf local-air-source.tar.gz
cd local-air
rustup target add armv7-unknown-linux-musleabihf
make installer
```

The archive provides the installer target. Use the full checkout for the other Make targets below. To include edits to `panel/web` in an archive build, install dependencies with `npm ci --prefix panel` and run `make installer CGS_WEB_PREBUILT=0`.

## Choose the renderer {#renderer}

The default installer uses software rendering. For Mali acceleration, add the GNU target alongside musl and rebuild in either source tree.

```sh
rustup target add armv7-unknown-linux-gnueabihf
make installer GPU=1
```

The Mali panel uses the CGS1 system glibc and loads `/usr/lib/libMali.so` at runtime. It can fall back to software rendering on driver failure. Both versions use the same static collector. Both load stock icons and fonts from the monitor through the `device-assets` feature. Keep SnowApp and its fonts installed.

| Output | Path |
| --- | --- |
| Host USB installer | `tools/target/release/local-air` |
| ARM collector | `station/target/portable/armv7-unknown-linux-musleabihf/release/local-air` |
| Software display | `panel/target/portable/armv7-unknown-linux-musleabihf/release/air-display` |
| Mali display | `panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display` |

Both builds write the same host filename. Save a separate copy for each variant. Run `tools/target/release/local-air info` to record both embedded build IDs. Use the host installer for [installation](./install) and the matching ARM files for [signing an update](./signing).

## Check a clean checkout {#checks}

The checks use offline Cargo commands. Populate each dependency cache once while online.

```sh
sh tools/run.sh fetch
for dir in station panel crates/air-offsets crates/device-assets crates/mqtt-profile; do
  cargo fetch --locked --manifest-path "$dir/Cargo.toml"
done
```

Without the private display assets you can still check the web sources, test the host tools and collector, and compile both ARM programs.

```sh
make web-check
make tools-check
(cd station && cargo test --offline --locked)
make installer
```

For the complete suite, restore your own local fonts and images in `panel/private`. Run `make check` for shell checks, Rust tests, ARM target checks and web checks. A missing private directory causes the panel tests to fail. Add `GPU=1` for GPU library tests and a Mali build, or `STAND=1` for the Docker simulation. These checks do not measure performance on a physical CGS1.

## Develop the web panel {#develop-the-web-panel}

With private assets available, start `make web-preview` in one terminal. Open [the local demo](http://127.0.0.1:18080) with username and password `root`. It uses simulated readings, a temporary profile and simulated confirmations.

In another terminal run `make web-dev`. Open [Vite](http://127.0.0.1:5173) for live edits. Its `/api/` requests go to the demo on port 18080. The Vite server alone can serve the frontend, but requests need the demo running.

Use `make web-check` for Oxfmt, Oxlint and Vue type checks. Run `make web-build` to inspect the production files in `panel/dist`.

## Prepare a distribution {#prepare-a-distribution}

- `make source` rebuilds the web panel and exports selected sources, locked dependency lists, notices and web files to `tools/target/local-air-source.tar.gz`. Keep backups, recordings and private assets out of distributions.
- On Apple Silicon macOS run `rustup component add rust-docs` and `make package`. This rebuilds the installer and source archive, writes `tools/target/local-air-macos-arm64.zip`, extracts it and verifies `SHA256SUMS`. The script uses `zip`, `unzip` and `shasum`.
- For Mali use `make source GPU=1` or `make package GPU=1` so the dependency notices match. The archive names stay the same. Review third-party notices and redistribution permissions before publishing.

## Build the documentation {#build-the-documentation}

VitePress has its own dependencies and output. The test command exercises browser USB backup with simulated packets.

```sh
npm ci --prefix site
npm test --prefix site
npm run build --prefix site
npm run preview --prefix site
```

Use `npm run dev --prefix site` for live editing. Publish `site/.vitepress/dist`. For a subdirectory build run `SITE_BASE=/local-air/ npm run build --prefix site`. Include both slashes. See the [reference](./reference) for project details.
