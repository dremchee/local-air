---
title: Update over Wi-Fi
description: Enable signed Local Air updates over USB, upload a .lair file in the web panel, approve it on the CGS1 and check the result.
---

# Update Local Air over Wi-Fi

On the stock firmware, the manufacturer controls the update process. Local Air installs only packages signed with a key you trust, and only after you approve each one on the touchscreen. If the new version fails its trial run, the monitor returns to the previous one.

Upload a signed **`.lair`** file from a computer on the same network, or let the monitor check the release channel once a day. Each package contains the sensor service and the display application with its web interface.

::: warning Preview feature
This procedure targets the first-generation CGS1 with system version 4.1.8_0287. Recovery after interrupted updates still needs testing on physical hardware. Keep the USB installer and [original startup backup](./cli#usb-backup) available throughout the update.
:::

## Check on the CGS1 {#on-device}

Connect the CGS1 to Wi-Fi with internet access. Open **Settings → System update → Check for updates**. The monitor verifies the signed release information and shows the version and release notes. Manual checks work even when daily checks are off.

If a new version is available, tap **Download**. Wait for **Update downloaded**. Connect power, charge to at least 50%, tap **Install** and confirm the restart. If you only see **Verify files**, use the web panel.

## Enable updates once over USB {#usb-setup}

Skip this section if **System → System update** already offers a signed firmware file picker.

The [browser installer](./install) sets up Wi-Fi updates when you confirm installation on the CGS1. After **Installation complete**, tap **Restart**. If you see **Done** instead of **Restart**, tap **Done** and restart the CGS1 manually. If **Settings → System update** still says Wi-Fi updates are unavailable after the restart, [enable updates with the command-line installer](./cli#ota-enable).

## Prepare for each update {#prepare-for-each-update}

- Keep the monitor on external power with at least 50% charge. Stay close enough to read and approve the request on the touchscreen.
- Enable [web access](./web) and sign in on a trusted local network. The panel uses unencrypted HTTP. Keep it off public networks and do not expose its port to the internet.
- Open **System → Settings and history → Download backup**. Check that the [JSON backup](./backup) reached your computer. Backup and restore are unavailable while an update is scheduled or being tested.
- Note both current build IDs under **System update**. Obtain the publisher's signed `.lair` package for this device. Keep the file intact.

## Check for releases online {#online}

Online checks are off by default. To turn them on, open **System → System update** and enable **Check for updates daily**. The switch appears once [updates are enabled over USB](#usb-setup).

- About 15 minutes after start-up and then once a day, the monitor requests `local-air-cgs1.lair` from the latest [GitHub release](https://github.com/dremchee/local-air/releases/latest) over HTTPS.
- The monitor reads only the signed header. To get an available update, review the release notes and select **Download**. If the published release changes before download, check again.
- A downloaded release waits under **System update** with **Signature verified, ready to install**. Continue from step 2 below. Nothing installs on its own.
- **Check now** runs one check immediately, even with the daily check off. After a failed check, the monitor retries in an hour.

The request reveals your public IP address to GitHub. It sends no readings, settings or identifiers other than the user agent `Local-Air-CGS1`.

## Upload and approve {#approve}

1. Under **System → System update**, select the package and click **Upload firmware**, or select **Download** after an [online check](#online). Wait for **Signature verified, ready to install**. The monitor checks the signature, release number, target and both program hashes. The current pair keeps running during upload.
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

During the trial, the monitor checks that the display and the sensor service keep working together. The check can take a few minutes, including the restart and Wi-Fi reconnection.

A failed trial or power loss during the switch can return the monitor to the previous verified pair. Once the trial starts, that release number is consumed even if the switch was interrupted. After success, the dispatcher releases the previous slot. The web panel offers no manual downgrade. Recovery changes the programs and leaves the settings and history database in place.

## If the update stops {#if-the-update-stops}

- **The browser disconnected.** Check the monitor first. Reopen the current address shown on its Web interface screen, sign in and read the status before repeating any action.
- **The file was rejected.** Check the target model, signing key and release number with the publisher. Download a fresh copy. The monitor rejects a repeat of the installed pair and releases at or below the last attempted number.
- **Maintenance is busy or space is low.** Wait for the current operation to finish. Upload needs free space for the whole package plus a reserve. A previously uploaded file can still occupy space.
- **Both versions failed to start.** The monitor can return to SnowApp. Use [USB recovery](./install#usb-rollback) to restore the original startup. Save the output of `./local-air status` for [troubleshooting](./troubleshooting).
