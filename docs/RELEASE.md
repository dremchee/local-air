# Preparing a public release

## From a clean clone

[GitHub Actions](../.github/workflows/pre-release.yml) checks the code and builds the [VitePress site](../site/README.md). After the checks pass on the main branch, on `v*` tags or in manual runs, `make package` builds one macOS arm64 installer. The collector uses musl. The display requires the CGS1 system glibc and the Mali-400 driver. Verify the first frame and check that the web diagnostics report `displayHeld: false` on a test device.

The `local-air-macos-arm64-<commit SHA>` artifact contains the installer ZIP, the source archive, both ARM binaries in `unsigned/` for local signing and SHA-256 checksums. GitHub retains it for seven days. Signing updates and publishing releases are separate steps.

After the site checks pass on `main`, the Pages job publishes the [website](https://dremchee.github.io/local-qp-cgs1/) and the [English](https://dremchee.github.io/local-qp-cgs1/docs.html) and [Russian](https://dremchee.github.io/local-qp-cgs1/ru/docs.html) guides. Only that job gets Pages and OIDC write permissions. Pull requests and tags do not deploy the site.

Complete the following checks before the first public release.

- Choose a project license and add it to the root and the distribution. Verify the provenance of assets, dependency terms, and notices in both archives.
- Review the entire published Git history, author names and addresses, test logs, network addresses, and snapshots. A secret scanner does not detect all personal data. Exclude OEM archives, local profiles, recordings, and private keys.
- Build from scratch without `panel/private`, open the ZIP, run `local-air info`, and verify the files, dependencies, and checksums. Perform a USB installation, OTA, and rollback on a separate device. A power loss at any stage must leave a path to a working system.
- Define the versioning and signing rules for [packages](OTA.md), the channel for verifying the public key fingerprint, and the procedure for replacing it over USB. Store the private key separately from Git and the pull request checking environment.
- Verify the deployed routes with `SITE_BASE=/local-qp-cgs1/`, HTTPS and no analytics on the installation page. Review access to prior artifacts and logs.

## First installation directly from the site

On the tested CGS1, the Rockchip USB device has VID `2207`, PID `0006`, and ADB interface `ff/42/01`. These attributes are suitable for a selection filter. They cannot be used to identify the CGS1 revision. Whether [WebUSB](https://developer.chrome.com/docs/capabilities/usb) works depends on browser support, the system driver, and access to the interface. Calling [requestDevice](https://developer.mozilla.org/en-US/docs/Web/API/USB/requestDevice) requires a secure context and a user action.

The [installation page](../site/content/install.md) has a [USB check and backup download](../site/.vitepress/theme/UsbProbe.vue). When the button is clicked, the browser shows the system device picker, checks the active interface and bulk endpoints, and claims and releases the interface. The probe sends no ADB commands and reads no personal data. A busy interface, for example when a local ADB is running, can interfere with the check.

A separate click on "Download boot backup" makes the [ADB client](../site/.vitepress/theme/adb.ts) fetch the file through the sync service. Only two paths are allowed: the stock boot and the saved original from the Local Air directory. The SHA-256 check runs in the browser against the list of supported boot images. The serial number is hashed locally to match the file to the device. The `local-air import-backup` command rechecks the file against the connected device. If only authorized ADB is supported, use the desktop utility.

### Next steps in the setup wizard

1. Verify access on a physical CGS1 with Chrome and Edge, then reading the state over a transport compatible with the factory adbd. Limit commands to the installer's fixed set. Compare the revision, OEM checksums, power, free space, and current boot mode with the `local-air check` result.
2. Use the single verified set of steps from the [USB installer](../tools/appliance/src/usb.rs). Separate the transport from the checks and script generation. Compare the results of the two transports on identical inputs. Do not maintain an independent copy of the switchover procedure in JavaScript.
3. Download the stock startup script to the computer and verify the copy before writing. Verify the package signature, transfer the pair to temporary memory, and check the hashes on the CGS1. Show the model, release, and changes before separate consent to a trial boot.
4. After the reboot, regain USB access and check the readings, counter growth, and history recording. Only then offer to make the installation permanent, enable OTA, and choose a trusted key.
5. Test permission denial, a busy interface, cable loss, tab closure, and power loss at each step. Resume based on the device state. Keep the standalone installer download and the rollback instructions available.

Until these stages are complete, the supported path for first installation is the [USB utility](../INSTALL.md).
