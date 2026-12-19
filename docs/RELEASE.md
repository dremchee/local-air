# Preparing a public release

## From a clean clone

[GitHub Actions](../.github/workflows/pre-release.yml) checks the code and builds the [VitePress site](../site/README.md). On the main branch and in manual runs, `make package` builds one CGS1 device package alongside the checks. Cargo and npm caches are saved only from main. Stable `v*` tags run only the [release workflow](OTA.md#online-channel). The collector uses musl. The display requires the CGS1 system glibc and the Mali-400 driver. Verify the first frame and check that the web diagnostics report `displayHeld: false` on a test device.

The `local-air-cgs1-<commit SHA>` artifact contains the source archive and a `cgs1/` folder with both ARM programs, the startup guard, the WebUSB plan, license notices and checksums. The optional maintenance CLI is built only by an explicit `make installer`. GitHub retains it for seven days. Signing updates and publishing releases are separate steps.

After the site checks pass on `main`, the Pages job publishes the [website](https://dremchee.github.io/local-air/) and the [English](https://dremchee.github.io/local-air/docs) and [Russian](https://dremchee.github.io/local-air/ru/docs) guides. Only that job gets Pages and OIDC write permissions. Pull requests and tags do not deploy the site.

Complete the following checks before the first public release.

- Choose a project license and add it to the root and the distribution. Verify the provenance of assets, dependency terms, and notices in both archives.
- Review the entire published Git history, author names and addresses, test logs, network addresses, and snapshots. A secret scanner does not detect all personal data. Exclude OEM archives, local profiles, recordings, and private keys.
- Build from scratch without `panel/private`, run `make package` and and verify the files, dependencies, and checksums. Perform a USB installation, OTA, and rollback on a separate device. A power loss at any stage must leave a path to a working system.
- Define the versioning and signing rules for [packages](OTA.md), the channel for verifying the public key fingerprint, and the procedure for replacing it over USB. Store the private key separately from Git and the pull request checking environment.
- Verify the deployed routes with `SITE_BASE=/local-air/`, HTTPS and no analytics on the installation page. Review access to prior artifacts and logs.

## First installation directly from the site

On the tested CGS1, the Rockchip USB device has VID `2207`, PID `0006`, and ADB interface `ff/42/01`. These attributes are suitable for a selection filter. They cannot be used to identify the CGS1 revision. Whether [WebUSB](https://developer.chrome.com/docs/capabilities/usb) works depends on browser support, the system driver, and access to the interface. Calling [requestDevice](https://developer.mozilla.org/en-US/docs/Web/API/USB/requestDevice) requires a secure context and a user action.

The [installation page](../site/content/install.md) has a [USB check and backup download](../site/.vitepress/theme/UsbProbe.vue). When the button is clicked, the browser shows the system device picker, checks the active interface and bulk endpoints, and claims and releases the interface. The probe sends no ADB commands and reads no personal data. A busy interface, for example when a local ADB is running, can interfere with the check.

A separate click on "Download boot backup" makes the [ADB client](../site/.vitepress/theme/adb.ts) fetch the file through the sync service. Only two paths are allowed: the stock boot and the saved original from the Local Air directory. The SHA-256 check runs in the browser against the list of supported boot images. The serial number is hashed locally to match the file to the device. The `local-air import-backup` command rechecks the file against the connected device. If only authorized ADB is supported, use the desktop utility.

### Browser release and verification

[UsbInstaller](../site/.vitepress/theme/UsbInstaller.vue) runs the [installation flow](../site/.vitepress/theme/usb-install.ts) over legacy ADB. The [plan generator](../tools/appliance/src/usb/web.rs) reuses the CLI shell templates. The selected monitor supplies the verified OEM file and the browser embeds it in its launcher. Neither the file nor the serial number goes to the server.

The Pages build serves a pinned release independently of the latest CI candidate. For Preview 1 only, [web-usb.py](../tools/web-usb.py) reads the published archive, checks the ZIP digest and extracts the two exact ARM byte ranges with independent digest checks. It never runs or serves the desktop binary. The site validates the Ed25519 signature of the generated plan before sending commands. That plan binds the hashes and lengths of the ARM pair and guard. Updating the plan without changing its pin fails the site tests.

For the next release, review the candidate in `tools/target/cgs1/` and verify the checksums, license files and hardware tests. Publish the exact reviewed device files as a versioned asset. Replace the Preview 1 extraction step with staging of those files into `site/content/public/usb/`. Update the preview label in the wizard. Run `node site/sign-usb.mjs` offline and review the new `usb-pin.ts` with the release change. The signing key is single-use, independent of OTA. The public key and signature ship in the site code. This check depends on the integrity of the site itself. Never sign on untrusted CI runners.

### Physical release checks

- Compare WebUSB and CLI results on an untouched CGS1 with Chrome and Edge. Confirm USB selection, power, S8, storage, backup and import. A device requesting ADB authorization must stop before any writes.
- Compare the original startup, generated launcher, manifest and both program hashes. Confirm that only a complete, verified RAM transfer can change application startup.
- Check reboot, touch, display progress, real sensor readings, history and permanent activation. Skip confirmation in another trial and verify the previous interface returns. Permanent rollback and OTA provisioning still use the maintenance CLI.
- Test permission denial, busy USB, cable loss, tab closure and power loss at each step. Reconnect before any retry. The browser only reuses an identical installed base. Stop on unknown or inconsistent files.
