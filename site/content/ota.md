---
title: Update over Wi-Fi
description: Enable signed Local Air updates over USB, upload a .lair file in the web panel, approve it on the CGS1 and check the result.
---

# Update Local Air over Wi-Fi

Once you enable updates over USB, you can upload a signed **`.lair`** file from a computer on the same network. Each package contains the sensor service (`air-service`) and the display application (`air-display`), including its web interface. You can upload a file yourself or let the monitor check the release channel once a day. Either way, the update installs only after you approve it on the touchscreen.

::: warning Preview feature
This procedure targets the first-generation CGS1 with system version 4.1.8_0287. Recovery after interrupted updates still needs testing on physical hardware. Keep the USB installer and [original startup backup](./install#usb-backup) available throughout the update.
:::

## Upgrading from 0.2.3 {#from-023}

On the CGS1 running 0.2.3, **Verify files** checks the installed programs. The USB hint on this screen appears even when Wi-Fi updates are enabled.

1. If the browser installer reported that updates were enabled and you haven't restarted since keeping Local Air, restart once. Leave power connected and charge to at least 50%.
2. On the CGS1, go to **Settings → Web interface** and enable **Wi-Fi access**. From the same network, [sign in](./web#login) at the address shown on the display and [back up settings and history](./backup).
3. In the web panel, open **System → System update → Check now**. The CGS1 needs internet access. You can leave daily checks off.
4. Wait for **Signature verified, ready to install**. Check the version, click **Install update** and [approve the request](#approve) on the CGS1 within 45 seconds. Keep power connected until the restart finishes.

If the online check fails, download the [signed .lair package](https://github.com/dremchee/local-air/releases/latest/download/local-air-cgs1.lair) and [upload it through the panel](#approve). If neither the check button nor the file picker appears after restarting, review [USB setup](#usb-setup).

## Check on the CGS1 {#on-device}

If the monitor offers **Settings → System update → Check for updates**, connect to Wi-Fi with internet access. You can check manually even when daily checks are off. The monitor verifies the package signature and stages the new version. Your current version keeps running until you approve installation.

Connect external power and charge to at least 50%. If you see **You have the latest version**, no action is needed. If an update is available, tap **Install**, review the version, confirm and wait for the restart. **Verify files** only verifies the installed programs. If that is the only button, use the web panel.

## Enable updates once over USB {#usb-setup}

Skip this section if **System → System update** already offers a signed firmware file picker.

The [browser installer](./install) does this step itself. Right after it keeps Local Air, it installs the public key of the project's releases, the same key that signs the installer files, and reports whether online updates are on. After successful setup the wizard may request a restart. Wait for the monitor to boot. For older packages, restart once when prompted. If it reports that updates are off, usually because the battery was below 50%, use the steps below.

1. Complete the [USB trial and activation](./install#keep) using an installer that supports `ota-enable`. Keep the same installer, the backup and the monitor together.
2. Obtain the release publisher's **32-byte Ed25519 public key**. Verify its fingerprint through a trusted channel before installing it. Anyone holding the matching private key can sign programs for your monitor. If you maintain your own releases, see [signing packages](./signing).
3. Connect the same monitor by USB. Keep it charging or fully charged with at least **50%** battery. Open a terminal in the installer directory. The example assumes the verified public key is named `release.pub` in that directory.

```sh
./local-air status
./local-air ota-enable release.pub
./local-air status
```

Before enabling updates, expect `session=ready`, `keep=yes` and `next=appliance`. The installer checks the running pair against its own packaged files, verifies your backup and installs the startup dispatcher and trusted key. When `status` shows `next=ota`, **restart the monitor normally once**. If USB disconnects, read `status` before retrying.

The dispatcher waits for the display and collector to report progress. Give them time to start, then refresh the web panel. The USB setup stays in place across Wi-Fi updates. Changing the trusted key or dispatcher requires USB service.

## Prepare for each update {#prepare-for-each-update}

- Keep the monitor on external power with at least 50% charge. Stay close enough to read and approve the request on the touchscreen.
- Enable [web access](./web) and sign in on a trusted local network. The panel uses unencrypted HTTP. Keep it off public networks and do not expose its port to the internet.
- Open **System → Settings and history → Download backup**. Check that the [JSON backup](./backup) reached your computer. Backup and restore are unavailable while an update is scheduled or being tested.
- Note both current build IDs under **System update**. Obtain the publisher's signed `.lair` package for this device. Keep the file intact.

## Check for releases online {#online}

Online checks are off by default. To turn them on, open **System → System update** and enable **Check for updates daily**. The switch appears once [updates are enabled over USB](#usb-setup).

- About 15 minutes after start-up and then once a day, the monitor requests `local-air-cgs1.lair` from the latest [GitHub release](https://github.com/dremchee/local-air/releases/latest) over HTTPS.
- The monitor first reads only the signed header. If the release is not newer than the installed or staged one, it stops after a few kilobytes. Otherwise it downloads both programs (about 10 MiB) and verifies them like an uploaded file.
- A downloaded release waits under **System update** with **Signature verified, ready to install**. Continue from step 2 below. Nothing installs on its own.
- **Check now** runs one check immediately, even with the daily check off. After a failed check, the monitor retries in an hour.

The request reveals your public IP address to GitHub. It sends no readings, settings or identifiers other than the user agent `Local-Air-CGS1`.

## Upload and approve {#approve}

1. Under **System → System update**, select the package and click **Upload firmware**, or wait for an [online check](#online) to download it. Wait for **Signature verified, ready to install**. The monitor checks the signature, release number, target and both program hashes. The current pair keeps running during upload.
2. Read the proposed version and release notes. If they match what you expected, click **Install update**.
3. Within **45 seconds**, check the requesting computer's address, version and release number on the CGS1. Tap **Allow** only for the request you made. **Deny** or a timeout leaves the verified file ready for another review.
4. After approval, the monitor rechecks the files, session, power and space. Once scheduled, installation can resume when power returns. **Keep power connected.** The monitor saves history, stops both programs and restarts automatically.
5. When Wi-Fi reconnects, sign in again. Check the update status, the two build IDs and fresh [sensor readings](./sensors). A release may change only one of the two IDs.

**Verify files** checks the currently installed local files. You can use it after a restart without scheduling another update.

## Interpret the result {#recovery}

| Status in System update | What to do |
| --- | --- |
| Signature verified, ready to install | Review the version. You can leave the package staged until you are ready. |
| Installation scheduled | Approval succeeded. Leave the monitor powered and wait for the restart. |
| Verifying update | The new pair is in its trial run. Wait for the local checks to finish. |
| Update installed | The new pair has passed. Check readings and the history graph. |
| Previous firmware restored | Record the failed release number. A corrected package needs a higher number. |

The monitor checks that both programs keep making progress, that the display has reached at least 20 sampling cycles and that it trails the collector by at most six cycles. The initial health check has a 120-second limit. Booting and reconnecting to Wi-Fi can take additional time.

A failed trial or power loss during the switch can return the monitor to the previous verified pair. Once the trial starts, that release number is consumed even if the switch was interrupted. After success, the dispatcher releases the previous slot. The web panel offers no manual downgrade. Recovery changes the programs and leaves the settings and history database in place.

## If the update stops {#if-the-update-stops}

- **The browser disconnected.** Check the monitor first. Reopen the current address shown on its Web interface screen, sign in and read the status before repeating any action.
- **The file was rejected.** Check the target model, signing key and release number with the publisher. Download a fresh copy. The monitor rejects a repeat of the installed pair and releases at or below the last attempted number.
- **Maintenance is busy or space is low.** Wait for the current operation to finish. Upload requires room for the entire package plus 12.5 MiB and at least 24 free filesystem entries. A previously uploaded file can still occupy space.
- **Both versions failed to start.** The monitor can return to SnowApp. Use [USB recovery](./install#usb-rollback) to restore the original startup. Save the output of `./local-air status` for [troubleshooting](./troubleshooting).
