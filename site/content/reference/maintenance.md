---
title: Maintenance and web commands
description: Maintenance routes for updates, backups, diagnostics, configuration commands and HTTP error codes.
---

[← HTTP API](../reference.md)

# Maintenance and web commands {#maintenance-and-updates}

The maintenance routes require a normal [web session](./web-api.md#web-api-authentication). The owner confirms install and restore operations on the physical LCD even with a custom web password. For failed requests, see [web API errors](#web-api-errors).

| Method and endpoint | Request | Success response |
| --- | --- | --- |
| GET `/api/maintenance` | No body | `ota`, `online`, `diagnostics`, `backup` |
| POST `/api/ota/upload` | Signed `.lair` bytes, up to 33,558,604 bytes | OTA status with `state:"ready"` |
| POST `/api/ota/install` | JSON such as `{"sequence":17}` | `{"ok":true}` after LCD approval and scheduling |
| POST `/api/ota/online` | JSON such as `{"enabled":true}` | Online channel status |
| POST `/api/ota/check` | `{}` | `{"ok":true}` once one check is queued |
| POST `/api/ota/download` | `{"sequence":17}` | `{"ok":true}` once the selected download is queued |
| GET `/api/debug-log` | No body | The [debug log](../web.md#debug-log) as text, up to 768 KiB |
| GET `/api/backup` | No body | JSON attachment up to 512 KiB |
| POST `/api/restore` | Backup JSON as binary file bytes, up to 512 KiB | `{"ok":true,"inserted":42}`, where inserted is the number of added history quarters |
| POST `/api/addons` | `{}` | Installed extension packages and the ones that failed to load, with their problems |
| POST `/api/addons/install` | `{"files":{…}}` as binary bytes, up to 1 MiB: the text of each file of a package folder by its path | `{"ok":true,"id":…,"version":…}`, or `{"ok":false,"errors":[…]}` with the file and JSON pointer of each problem |
| POST `/api/addons/remove` | `{"name":"home.rooms"}` | `{"ok":true}`. The values of its settings are kept |

The upload routes require `Content-Type: application/octet-stream`, exact `Content-Length` and the same Origin as [other POST requests](./web-api.md#web-api-authentication). Uploads are raw files; multipart and chunked uploads are unsupported. Only one maintenance operation runs at any moment. Upload reception has a 120-second deadline. Install and restore confirmation expires after 45 seconds. An approved install also checks power, battery charge, active session, package authenticity and space.

The OTA object contains `enabled`, `state`, `sequence`, `version` and `notes`. Valid states are `disabled`, `idle`, `ready`, `pending`, `trial`, `installed` and `rollback`. When unavailable, the state is disabled and sequence is zero. Candidate version and notes may be empty. Install is only scheduled when its response succeeds. Follow the persistent state after the restart; a lost HTTP response does not prove success or failure. See [updates](../ota.md) and [signing releases](../signing.md).

The online object contains `enabled` (the daily check), `checking`, `downloading`, `downloadFailed`, `checked` (Unix seconds of the last completed operation, zero before the first one), `result` and `sequence`. Results are `available`, `current`, `staged`, `downloaded`, `busy`, `network`, `invalid` and `storage`, or an empty string before the first check. The last result is kept in memory until the display restarts. A downloaded release appears in the OTA object as `ready`. See [online checks](../ota.md#online).

When an update is available, `online.offer` includes `sequence`, `version` and `notes`. Send `offer.sequence` to request a download. If the release changes, run a new check.

Diagnostics expose `uptimeSeconds`, `freeKiB`, `memoryKiB`, `batteryPercent`, `charging`, `renderer`, `displayHeld`, `cycles` and `journalKiB` (debug log size). Missing numeric or Boolean data is null. On the stock kernel memory is derived from MemFree. The charging flag means external supply is available, including full battery. The renderer is Mali or a dash if unknown. When `displayHeld` is true the LCD has stopped updating. The `cycles` counter tracks measurements.

The [backup](../backup.md) contains local history and settings. Credentials, network configuration and signing keys stay on the monitor. In the new build, missing quarter-hours and the settings to apply are committed together. After a power loss, Local Air completes a committed restore on startup. Check settings and history before retrying. Repeated imports keep existing quarters.

## Other commands {#other-commands}

Authenticated POST endpoints also support changing screen and sensors (`/api/display`, `/api/sensors`), regional/time settings (`/api/regional`, `/api/time`), MQTT profile and report (`/api/mqtt`, `/api/report`), weather (`/api/weather`, `/api/weather/result`), Wi-Fi (`/api/wifi`), local file verification (`/api/verify`), screen preview (`/api/preview`), reset (`/api/reset`) and stopping web access (`/api/stop`).

Some writes include the previous settings or active profile revision to detect concurrent changes. The detailed fields are documented in `API.md`. Prefer the panel controls for ordinary configuration. Avoid automatically replaying a side-effecting request after loss of connection.

## Web API errors {#web-api-errors}

JSON errors usually have an empty object as body. Interpret the HTTP status code.

| HTTP | Meaning |
| --- | --- |
| 400 | Invalid HTTP request or headers, unsupported size/type or invalid login form |
| 401 | Session missing, expired or revoked, or incorrect login credentials |
| 403 | LCD confirmation was declined/timed out, or current password was rejected |
| 404 | Unknown route or unsupported method/path combination |
| 408 | Maintenance upload timed out |
| 409 | Conflict, outdated profile/sequence, unavailable operation, insufficient power, or pending restore |
| 422 | Unsupported values, malformed backup or invalid update package |
| 429 | Login attempt limit or existing confirmation request |
| 500 | Internal error, including failed writes |
| 503 | Request queue, maintenance operation or SSE slots busy, or unavailable data |
| 507 | Insufficient flash space for the update |

On a failed POST, read the status and actual values before retrying. A write may have completed even when its response was lost. For a recoverable session error, log in again from the web interface. See [troubleshooting](../troubleshooting.md).
