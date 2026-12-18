# Preparing a public release

## From a clean clone

[GitHub Actions](../.github/workflows/pre-release.yml) checks the code and builds the [VitePress site](../site/README.md). For the main branch, `v*` tags, and manual runs, two installer variants for macOS arm64 are built after the checks pass. The CPU version uses musl, and the Mali version uses the system glibc and a software fallback. The artifacts include the ZIP, the sources, a pair of ARM programs in the `unsigned` directory for local signing, and SHA-256 checksums. They are retained for seven days. The workflow has read access to the repository contents. Update signing, release publishing, and site deployment are performed separately.

Complete the following checks before the first public release.

- Choose a project license and add it to the root and the distribution. Verify the provenance of assets, dependency terms, and notices in both archives.
- Review the entire published Git history, author names and addresses, test logs, network addresses, and snapshots. A secret scanner does not detect all personal data. Exclude OEM archives, local profiles, recordings, and private keys.
- Build from scratch without `panel/private`, open the ZIP, run `local-air info`, and verify the files, dependencies, and checksums. Perform a USB installation, OTA, and rollback on a separate device. A power loss at any stage must leave a path to a working system.
- Define the versioning and signing rules for [packages](OTA.md), the channel for verifying the public key fingerprint, and the procedure for replacing it over USB. Store the private key separately from Git and the pull request checking environment.
- Agree on the site address, and verify routes with the real `SITE_BASE`, HTTPS, and the absence of analytics on the installation page. Before changing visibility, check access to old artifacts and logs once more.

## First installation directly from the site

On the tested CGS1, the Rockchip USB device has VID `2207`, PID `0006`, and ADB interface `ff/42/01`. These attributes are suitable for a selection filter. They cannot be used to identify the CGS1 revision. Whether [WebUSB](https://developer.chrome.com/docs/capabilities/usb) works depends on browser support, the system driver, and access to the interface. Calling [requestDevice](https://developer.mozilla.org/en-US/docs/Web/API/USB/requestDevice) requires a secure context and a user action.

The [installation page](../site/install.md) has a [USB check and backup download](../site/.vitepress/theme/UsbProbe.vue). When the button is clicked, the browser shows the system device picker, checks the active interface and bulk endpoints, and claims and releases the interface. The probe sends no ADB commands and reads no personal data. A busy interface, for example when a local ADB is running, can interfere with the check.

A separate click on "Download boot backup" makes the [ADB client](../site/.vitepress/theme/adb.ts) fetch the file through the sync service. Only two paths are allowed: the stock boot and the saved original from the Local Air directory. The SHA-256 check runs in the browser against the list of supported boot images. The serial number is hashed locally to match the file to the device. The `local-air import-backup` command rechecks the file against the connected device. If only authorized ADB is supported, use the desktop utility.

### Next steps in the setup wizard

1. Verify access on a physical CGS1 with Chrome and Edge, then reading the state over a transport compatible with the factory adbd. Limit commands to the installer's fixed set. Compare the revision, OEM checksums, power, free space, and current boot mode with the `local-air check` result.
2. Use the single verified set of steps from the [USB installer](../tools/appliance/src/usb.rs). Separate the transport from the checks and script generation. Compare the results of the two transports on identical inputs. Do not maintain an independent copy of the switchover procedure in JavaScript.
3. Download the stock startup script to the computer and verify the copy before writing. Verify the package signature, transfer the pair to temporary memory, and check the hashes on the CGS1. Show the model, release, and changes before separate consent to a trial boot.
4. After the reboot, regain USB access and check the readings, counter growth, and history recording. Only then offer to make the installation permanent, enable OTA, and choose a trusted key.
5. Test permission denial, a busy interface, cable loss, tab closure, and power loss at each step. Resume based on the device state. Keep the standalone installer download and the rollback instructions available.

Until these stages are complete, the supported path for first installation is the [USB utility](../INSTALL.md).
