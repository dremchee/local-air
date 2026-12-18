---
title: Sign an update
description: Prepare a compatible Local Air release, sign the two ARM programs offline and verify the result on a test CGS1.
---

# Sign an update

This guide is for maintainers who distribute their own builds. If you already have a signed `.laota` file, follow [Update over Wi-Fi](./ota).

## Create the signing key once {#key}

Use a trusted signing computer with a [prepared checkout](./build). Fetch dependencies before going offline. Run the commands from the project root. Keep the keys outside your repository and any directory published by the website.

```sh
mkdir -m 700 "$HOME/local-air-signing"
cargo run --locked --manifest-path panel/Cargo.toml --features device-assets --example ota -- \
  keygen "$HOME/local-air-signing/release.pk8" "$HOME/local-air-signing/release.pub"
```

- **`release.pk8`** is the private signing key. Keep an offline backup. The signer expects a regular file with owner-only permissions, such as `0600`. Keep it off the monitor and out of build artifacts.
- **`release.pub`** contains the 32 raw bytes of the Ed25519 public key. Share it with users and provide its fingerprint through a trusted channel. After [keeping the USB installation](./install#keep), install the public key with [`ota-enable`](./ota#usb-setup) and restart once.

Reuse the key for subsequent releases. Changing the trusted key or startup dispatcher requires USB access. The tool refuses to overwrite an existing file.

## Prepare a release {#release}

[Build both programs](./build#renderer) from the same revision. Save the build IDs from `tools/target/release/local-air info`. The example uses the ARM outputs of `make installer GPU=1`. For a software display build, replace only the panel target with `armv7-unknown-linux-musleabihf`.

| Argument | Rule |
| --- | --- |
| Sequence | Integer from 1 to 4,294,967,295. Assign a higher number to every release, including a fix after rollback. |
| Version | 1–32 ASCII letters, digits or characters from `.-+_`. Shown to users. The sequence determines ordering. |
| Notes | Up to 2,048 UTF-8 bytes. Only line feeds are allowed as control characters. |
| Program files | ARM collector first, ARM display second. Each may be up to 16 MiB. The host installer cannot be used here. |

The numbers and notes below are examples. Choose a new output filename for every package.

```sh
cargo run --locked --manifest-path panel/Cargo.toml --features device-assets --example ota -- \
  pack "$HOME/local-air-signing/release.pk8" 17 0.2.0 "Release notes" \
  station/target/portable/armv7-unknown-linux-musleabihf/release/local-air \
  panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display \
  local-air-17.laota
```

The tool checks the ARM ELF header, program roles, paths and compatibility markers. Test settings and SQLite compatibility in both directions. Automatic rollback restores the programs only. An incompatible database migration could leave the previous pair unable to read the data.

## Verify before distributing {#verify}

1. Save a [settings and history backup](./backup) from a test monitor. Keep its USB installer and original startup file.
2. [Upload the package](./ota#approve). Verify the displayed version, release number and notes. Approve the request on the monitor.
3. After restart, check the [update result](./ota#recovery), both expected build IDs, new readings and previous history. Record the result against the release number. A successful signature check alone says nothing about startup or data compatibility.

## Package layout {#format}

The format is defined in `panel/src/web/package.rs`. The file starts with `LAOTA001`, a four-byte big-endian JSON length and the original UTF-8 JSON (up to 4,096 bytes). A 64-byte Ed25519 signature covers those three fields. The signed JSON identifies the target, layout and release and includes each program’s size and SHA-256 digest. The two uncompressed images follow the signature. There are no archive paths or optional payloads.
