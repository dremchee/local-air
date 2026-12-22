---
title: Sign an update
description: Prepare a compatible Local Air release, sign the two ARM programs offline and verify the result on a test CGS1.
---

# Sign an update

This guide is for maintainers who distribute their own builds. If you already have a signed `.lair` file, follow [Update over Wi-Fi](./ota).

## Create the signing key once {#key}

Use a trusted signing computer with a [prepared checkout](./build). Fetch dependencies before going offline. Run the commands from the project root. Keep the keys outside your repository and any directory published by the website.

```sh
mkdir -m 700 "$HOME/local-air-signing"
cargo run --locked --manifest-path panel/Cargo.toml --features device-assets --example ota -- \
  keygen "$HOME/local-air-signing/release.pk8" "$HOME/local-air-signing/release.pub"
```

- **`release.pk8`** is the private signing key. Keep an offline backup. The signer expects a regular file with owner-only permissions, such as `0600`. Keep it off the monitor and out of build artifacts.
- **`release.pub`** contains the 32 raw bytes of the Ed25519 public key. Share it with users and provide its fingerprint through a trusted channel. After [keeping the USB installation](./cli#keep), install the public key with [`ota-enable`](./ota#usb-setup) and restart once.

Reuse the key for subsequent releases. Changing the trusted key or startup dispatcher requires USB access. The tool refuses to overwrite an existing file.

## Fingerprint of the Local Air key {#fingerprint}

Official releases are signed with one key. The SHA-256 of its 32-byte `release.pub` is:

```text
d424f16eb8441c08fea9760833c1b0fa9dd9825c8a89f5e8f4dfe84fd161ba09
```

The browser installer pins the same key. To compare your copy, run `shasum -a 256 release.pub`.

## Prepare a release {#release}

[Build both programs](./build#renderer) from the same revision. Save the build IDs from `target/release/local-air info`. The example uses the ARM outputs of `make installer`.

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
  target/armv7-unknown-linux-musleabihf/firmware/air-service \
  target/armv7-unknown-linux-gnueabihf/firmware/air-display \
  local-air-17.lair
```

The tool checks the ARM ELF header, program roles, paths and compatibility markers. Test settings and SQLite compatibility in both directions. Automatic rollback restores the programs only. An incompatible database migration could leave the previous pair unable to read the data.

## Publish through GitHub Actions {#actions}

The project's own releases are signed in CI. The [release workflow](https://github.com/dremchee/local-air/blob/main/.github/workflows/release.yml) starts on a stable tag such as `v0.2.0`. It runs all checks and builds the pair with `make firmware`. Only if both succeed does it sign the pair and publish a GitHub release with `local-air-cgs1.lair` and its SHA-256. Monitors with [online checks](./ota#online) find the newest release by that fixed asset name. The same run adds `local-air-cgs1-usb.tar` for the [browser installer](./install), signed with the same key. Its last job rebuilds this site, so the installer always offers the latest release.

- **Release number.** The workflow derives it from the tag as `MAJOR × 1,000,000 + MINOR × 1,000 + PATCH`, so `v0.2.0` becomes 2000. Each part may have up to three digits. Tags with a suffix, such as `v0.3.0-rc.1`, do not start the workflow.
- **Notes.** The subjects of the commits since the previous stable tag, without merges, one per line. A long list is cut to stay within the 2,048-byte limit. The same text becomes the GitHub release description.
- **Key.** The private key is the `OTA_SIGNING_KEY` secret of the `release` environment. Create it once with `sh tools/ota-keygen.sh`. The script needs an authenticated `gh`, writes the key pair to `~/local-air-signing` and uploads the private key without printing it. Back up `release.pk8` offline and install `release.pub` on each monitor with `ota-enable`.

A key stored in CI protects against a tampered download, mirror or upload. It does not protect against someone who controls the repository or its workflows. Limit who can push tags and edit the `release` environment. You can require reviewers for that environment in the repository settings.

Start a release from an up-to-date `main` with one command:

```sh
sh tools/release.sh patch
```

Use `minor`, `major` or an exact `X.Y.Z` instead of `patch`. The script takes the newer of the Cargo version and the latest stable tag, raises it, updates the versions of `air-display`, `air-service` and the installer with their lock files. It then commits `Release vX.Y.Z`, tags the commit, shows the release notes and asks before pushing `main` and the tag. `--dry-run` prints only the next version, `--check` runs `make check-all` on your computer first and `--yes` pushes without asking. Commits named `Release v…` are left out of the notes.

## Verify before distributing {#verify}

1. Save a [settings and history backup](./backup) from a test monitor. Keep its USB installer and original startup file.
2. [Upload the package](./ota#approve). Verify the displayed version, release number and notes. Approve the request on the monitor.
3. After restart, check the [update result](./ota#recovery), both expected build IDs, new readings and previous history. Record the result against the release number. A successful signature check alone says nothing about startup or data compatibility.

## Package layout {#format}

The format is defined in `panel/src/services/package.rs`. The file starts with `LAIRPKG1`, a four-byte big-endian JSON length and the original UTF-8 JSON (up to 4,096 bytes). A 64-byte Ed25519 signature covers those three fields. The signed JSON identifies the target, layout and release and includes each program’s size and SHA-256 digest. The two uncompressed images follow the signature. There are no archive paths or optional payloads.
