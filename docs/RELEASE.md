# Preparing a public release

## From a clean clone

[GitHub Actions](../.github/workflows/pre-release.yml) runs only for a `Release v…` commit on main and in manual runs. Pull requests and other pushes start nothing, so run `make check-all` before a release. [release.sh](../tools/release.sh) does it by default. A run checks the code, builds the [VitePress site](../site/README.md) and runs `make sdk-archive`, which builds the [add-on SDK](../sdk/README.md) for a Mac with Apple silicon. The SDK is tried in an empty folder and its archive is kept with the run for seven days. For a release commit, a separate job then adds `local-air-sdk-macos-arm64.tar.gz` and its SHA-256 to the published GitHub release. The release does not wait for it. If no Mac runner is free, rerun the failed jobs. Manual runs also build one CGS1 device package with `make package`. Cargo and npm caches are saved only from main. Stable `v*` tags run only the [release workflow](OTA.md#online-channel). The collector uses musl. The display requires the CGS1 system glibc and the Mali-400 driver. Verify the first frame and check that the web diagnostics report `displayHeld: false` on a test device.

The `local-air-cgs1-<commit SHA>` artifact contains the source archive and a `cgs1/` folder with `air-service`, `air-display`, the startup guard, the WebUSB plan, license notices and checksums. The optional maintenance CLI is built only by an explicit `make installer`. GitHub retains it for seven days. Signing updates and publishing releases are separate steps.

After the site checks pass in such a run on `main`, the Pages job publishes the [website](https://dremchee.github.io/local-air/) and the [English](https://dremchee.github.io/local-air/docs) and [Russian](https://dremchee.github.io/local-air/ru/docs) guides. Only that job gets Pages and OIDC write permissions, and only the SDK upload can write to a release. Tags do not deploy the site.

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

The Pages installer always serves the latest stable release. The [release workflow](../.github/workflows/release.yml) builds `local-air-cgs1-usb.tar` next to the OTA package: the ARM pair, the guard, the generated `plan.json`, license notices and `plan.sig`. The signature covers `LAIRUSB1` followed by the plan and uses the OTA release key, whose public half is pinned in `usb-pin.ts`. The run on main for the `Release v…` commit waits until that release is published, then builds Pages, which unpacks that archive. The site checks the signature before sending commands, and the plan binds the hashes and lengths of the ARM pair and guard. The wizard shows the version from the plan.

Before tagging, review the candidate from the main branch in `tools/target/cgs1/` and verify the checksums, license files and hardware tests. Pages also fetches the first 4172 bytes of the OTA package to verify the signed header against the USB files. Before supporting updates from a new installed base, register its two signed manifest hashes and follow the [USB update checks](OTA.md#usb-updates-on-an-installed-monitor). Rotating the release key means replacing `usb-pin.ts` and enabling OTA again with the new public key.

### Physical release checks

- Compare WebUSB and CLI results on an untouched CGS1 with Chrome and Edge. Confirm USB selection, power, S8, storage, backup and import. A device requesting ADB authorization must stop before any writes.
- Compare the original startup, generated launcher, manifest and both program hashes. Confirm that only a complete, verified RAM transfer can change application startup.
- Check reboot, touch, display progress, real sensor readings, history and permanent activation. Skip confirmation in another trial and verify the previous interface returns. Permanent rollback and OTA provisioning still use the maintenance CLI.
- Test permission denial, busy USB, cable loss, tab closure and power loss at each step. Reconnect before any retry. Check an identical installation and an upgrade from each recognized base. Verify history and settings after restart. Stop on unknown or inconsistent files.
