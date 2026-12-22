---
title: Update over Wi-Fi
description: Check for Local Air updates on the CGS1 or upload a signed .lair file in the web panel, approve it on the touchscreen and check the result.
---

# Update Local Air over Wi-Fi

On the stock firmware, the manufacturer decides what to install and when. Local Air installs only packages signed with a trusted key, and only after you approve each one on the touchscreen. If the new version fails its trial run, the monitor returns to the previous one. Settings and history stay in place either way.

A package is a signed **`.lair`** file with the sensor service and the display app, web panel included. Wi-Fi updates are set up when you confirm the [USB install](./install). If **System update** says they are unavailable, [enable them from the terminal](./cli#ota-enable) once.

## Before an update {#prepare-for-each-update}

- Charge to at least 50%. It is better to keep the monitor plugged in. If Local Air was installed over USB before version 0.2.14, the cable is required. Stay near the monitor to approve the request.
- [Download a backup](./backup). Backup and restore are unavailable while an update is scheduled or on trial.

## Update from the CGS1 {#on-device}

1. Connect to Wi-Fi with internet access and open **Settings → System update → Check for updates**. The monitor shows the new version and its release notes.
2. Tap **Download** and wait for **Update downloaded**.
3. Read what is new and tap **Install and restart**. The installation starts at once.

## Update from the web panel {#approve}

1. Sign in to the [web panel](./web) on a trusted network and open **System → System update**.
2. Select the `.lair` file and click **Upload firmware**, or **Download** after an [online check](#online). Wait for **Signature verified, ready to install**. The monitor checks the signature, release number, target and program hashes while the current version keeps running.
3. Read the version and release notes and click **Install update**.
4. Within 45 seconds, check the computer's address, version and release number on the CGS1 and tap **Allow**. **Deny** or a timeout keeps the verified file for later.
5. The monitor saves history, stops both programs and restarts. Keep power connected. If power fails after approval, the install resumes when it returns.
6. Sign in again and check the status, the build IDs and fresh [readings](./sensors). A release may change only one of the two IDs.

**Verify files** checks the installed files at any time without installing anything.

## Daily check {#online}

Turn on **Check for updates daily** under **System → System update**. About 15 minutes after start-up and then once a day, the monitor fetches the signed header of `local-air-cgs1.lair` from the latest [GitHub release](https://github.com/dremchee/local-air/releases/latest) over HTTPS. A new version waits for you to select **Download**, and nothing installs on its own. **Check now** runs one check at once. After a failed check, the monitor retries in an hour.

GitHub sees your public IP address. The request carries no readings, settings or identifiers other than the user agent `Local-Air-CGS1`.

## Result {#recovery}

| Status | What it means |
| --- | --- |
| Signature verified, ready to install | The package is checked and waits for your approval. |
| Installation scheduled | Approved. Leave the monitor on power and wait for the restart. |
| Verifying update | The new version is on trial: the display and sensor service must keep working together. This can take a few minutes. |
| Update installed | The trial passed. Check readings and history. |
| Previous firmware restored | The trial failed. A corrected package needs a higher release number. |

Once a trial starts, its release number is used up, even if the switch was interrupted. The web panel has no manual downgrade.

## If the update stops {#if-the-update-stops}

- **The browser lost the connection.** Look at the CGS1 first. Open the address from its Web interface screen, sign in and read the status before you repeat anything.
- **The file was rejected.** Check the model, signing key and release number with the publisher and download a fresh copy. The monitor rejects the installed version and any release number at or below the last attempt.
- **Maintenance is busy or space is low.** Wait for the current operation to finish. The upload needs room for the whole package plus a reserve, and an earlier upload may still take space.
- **Both versions failed to start.** The monitor returns to SnowApp. Use [USB recovery](./install#usb-rollback) and save the output of `./local-air status` for [troubleshooting](./troubleshooting).
