# Preparing a public release

The firmware and the site are released separately. Both take the code from `main`. The simulator comes with the firmware.

| What | Start | Result |
| --- | --- | --- |
| [Firmware](../.github/workflows/release.yml) | `sh tools/release.sh patch` | Signed release `vX.Y.Z`, then the site is deployed |
| [Simulator](../.github/workflows/simulator.yml) | Together with the firmware | `local-air-simulator-macos.zip` in the same release |
| [Site](../.github/workflows/site.yml) | `gh workflow run site.yml` | [Website](https://dremchee.github.io/local-air/) and guides |

Pull requests and ordinary pushes start nothing. The site can also be started on the Actions page.

## Firmware

[release.sh](../tools/release.sh) raises the version, commits, tags and pushes. It runs no tests unless started with `--check`, which runs `make check-all` first. The tag starts the [release workflow](OTA.md#online-channel), which signs and publishes the ARM pair. Its last job starts the site workflow, because the browser installer on the site carries a copy of the latest firmware.

The release workflow runs the [checks](../.github/workflows/checks.yml) on Ubuntu while it builds the firmware. It signs and publishes only after all of them pass. If one fails, the tag stays without a release and monitors see no update. Rerun the failed jobs, or fix the cause and release the next version. The tests run in two halves, `cargo xtask ci screen` and `cargo xtask ci rest`. The first one also builds the example add-ons and runs them in the panel. The simulator is tested only on a Mac, by `make check`, `release.sh --check` and its own workflow.

## Simulator

After the firmware is published, a Mac on GitHub tests the simulator, builds it and adds it to the release. If that fails, the release stays valid, without a simulator: rerun the failed job. The app is for Macs with Apple silicon and macOS 11 or newer. It is signed without an Apple certificate, so macOS asks for permission before the first start. New add-ons made in it take `air-addon` from the tag of the release.

`make simulator` builds the same archive in `tools/target/`, for the latest tag or for `TAG=vX.Y.Z`. `gh workflow run simulator.yml` tries the tests and the build on GitHub without a release and keeps the archive on the page of the run. To check an archive, unpack it outside the repository, start the app and open an empty folder in the **Project** tab: the add-on has to build and run.

## Site

The [site workflow](../.github/workflows/site.yml) fetches the signed USB files of the latest firmware release, then tests, builds and publishes the site. Only its Pages job gets the Pages and OIDC write permissions. GitHub Pages accepts deployments from `main` only. A deployment publishes all texts on `main`, including those about features that are not released yet.

## From a clean clone

`make package` builds one CGS1 device package. `tools/target/` then contains the source archive and a `cgs1/` folder with `air-service`, `air-display`, the startup guard, the WebUSB plan, license notices and checksums. The optional maintenance CLI is built only by an explicit `make installer`. Cargo and npm caches are saved only from main.

The collector uses musl. The display requires the CGS1 system glibc and the Mali-400 driver. Verify the first frame and check that the web diagnostics report `displayHeld: false` on a test device.

### Checking a clean clone

Clone the repository into an empty folder and run the steps of the workflow there: `npm ci --prefix panel`, `cargo xtask ci`, `cargo xtask arm-check` and `make package`. After the crates moved to the architecture groups, all of them pass on a Mac without `panel/private`. Neither archive contains stock graphics, home paths or keys. Of the panel's private folder only the openly licensed Roboto font is included. To try the signing without the release key, create a throwaway key with `ota keygen` from [the signing example](../panel/examples/ota.rs) and pass it to `tools/ota-release.sh pack`. The plan signature verifies, and a changed plan is rejected.

Clippy and the full suite on Ubuntu run in GitHub Actions. The Rust tests, except those of the desktop preview, also pass on Linux without it: build them on the Mac for `aarch64-unknown-linux-musl` with Zig as the C compiler and run them in the `busybox` image of the stand. The installer tests need `shasum`, which that image lacks. A script that calls `sha256sum` is enough.

Complete the following checks before the first public release.

- Choose a project license and add it to the root and the distribution. Verify the provenance of assets, dependency terms, and notices in both archives.
- Review the entire published Git history, author names and addresses, test logs, network addresses, and snapshots. A secret scanner does not detect all personal data. Exclude OEM archives, local profiles, recordings, and private keys.
- Build from scratch without `panel/private`, run `make package` and verify the files, dependencies, and checksums. Perform a USB installation, OTA, and rollback on a separate device. A power loss at any stage must leave a path to a working system.
- Define the versioning and signing rules for [packages](OTA.md), the channel for verifying the public key fingerprint, and the procedure for replacing it over USB. Store the private key separately from Git and the environment that runs the checks.
- Verify the deployed routes with `SITE_BASE=/local-air/`, HTTPS and no analytics on the installation page. Review access to prior artifacts and logs.

## First installation directly from the site

On the tested CGS1, the Rockchip USB device has VID `2207`, PID `0006`, and ADB interface `ff/42/01`. These attributes are suitable for a selection filter. They cannot be used to identify the CGS1 revision. Whether [WebUSB](https://developer.chrome.com/docs/capabilities/usb) works depends on browser support, the system driver, and access to the interface. Calling [requestDevice](https://developer.mozilla.org/en-US/docs/Web/API/USB/requestDevice) requires a secure context and a user action.

The [installation page](../site/content/install.md) has a [USB check and backup download](../site/.vitepress/theme/UsbProbe.vue). When the button is clicked, the browser shows the system device picker, checks the active interface and bulk endpoints, and claims and releases the interface. The probe sends no ADB commands and reads no personal data. A busy interface, for example when a local ADB is running, can interfere with the check.

A separate click on "Download boot backup" makes the [ADB client](../site/.vitepress/theme/adb.ts) fetch the file through the sync service. Only two paths are allowed: the stock boot and the saved original from the Local Air directory. The SHA-256 check runs in the browser against the list of supported boot images. The serial number is hashed locally to match the file to the device. The `local-air import-backup` command rechecks the file against the connected device. If only authorized ADB is supported, use the desktop utility.

### Browser release and verification

[UsbInstaller](../site/.vitepress/theme/UsbInstaller.vue) runs the [installation flow](../site/.vitepress/theme/usb-install.ts) over legacy ADB. The [plan generator](../tools/appliance/src/usb/web.rs) reuses the CLI shell templates. The selected monitor supplies the verified OEM file and the browser embeds it in its launcher. Neither the file nor the serial number goes to the server.

The Pages installer always serves the latest stable release. The [release workflow](../.github/workflows/release.yml) builds `local-air-cgs1-usb.tar` next to the OTA package: the ARM pair, the guard, the generated `plan.json`, the [update commands](OTA.md#usb-updates-on-an-installed-monitor), license notices and a signature for the plan and the commands. The signature covers `LAIRUSB1` followed by the plan and uses the OTA release key, whose public half is pinned in `usb-pin.ts`. After publishing, it starts the site workflow, which unpacks that archive. The site checks the signature before sending commands, and the plan binds the hashes and lengths of the ARM pair and guard. The wizard shows the version from the plan.

Before tagging, review the candidate from the main branch in `tools/target/cgs1/` and verify the checksums, license files and hardware tests. Pages also fetches the first 4172 bytes of the OTA package to verify the signed header against the USB files. Each deployment also lists all published releases as [versions that can be updated](OTA.md#usb-updates-on-an-installed-monitor). After a change of the startup scripts, follow the [USB update checks](OTA.md#usb-updates-on-an-installed-monitor). Rotating the release key means replacing `usb-pin.ts` and enabling OTA again with the new public key.

### Physical release checks

- Compare WebUSB and CLI results on an untouched CGS1 with Chrome and Edge. Confirm USB selection, power, S8, storage, backup and import. A device requesting ADB authorization must stop before any writes.
- Compare the original startup, generated launcher, manifest and both program hashes. Confirm that only a complete, verified RAM transfer can change application startup.
- Check reboot, touch, display progress, real sensor readings, history and permanent activation. Skip confirmation in another trial and verify the previous interface returns. Permanent rollback and OTA provisioning still use the maintenance CLI.
- Test permission denial, busy USB, cable loss, tab closure and power loss at each step. Reconnect before any retry. Check an identical installation and an upgrade from each recognized base. Verify history and settings after restart. Stop on unknown or inconsistent files.
