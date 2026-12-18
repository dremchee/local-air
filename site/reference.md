---
title: HTTP API reference
description: Local collector and authenticated web API endpoints, maintenance, session rules and read-only examples.
---

# HTTP API reference

The Local Air collector and the web interface provide separate HTTP services. Choose the interface according to where your client is running.

| Consumer | Interface |
| --- | --- |
| Tools running on the CGS1 | Collector at `http://127.0.0.1:18787`, endpoints `/v1/*` and `/health` |
| Browser or trusted LAN management client | Authenticated web panel at the IPv4 address shown on the CGS1, endpoints `/api/*` |
| Home Assistant, independent telemetry consumer | [MQTT](./mqtt) through a configured broker |
| Developers without hardware | [Local simulation and preview](./build) |

The collector listens on loopback and accepts read-only requests. The web service listens on the private IPv4 address of wlan0 when the owner enables web access. The two services do not proxy each other. The web endpoints belong to the delivered UI and can evolve with its version.

## Local collector {#local-collector}

In the autonomous installation the service listens on `127.0.0.1:18787` within the CGS1. It requires no password on loopback, accepts HTTP/1.0 and HTTP/1.1 GET, returns JSON in UTF-8 and closes the connection.

Use the USB connection to make a request inside a compatible, already configured CGS1. These requests read current state or history.

```sh
adb -d shell "curl --noproxy '*' -fsS -m 2 http://127.0.0.1:18787/v1/state"
adb -d shell "curl --noproxy '*' -fsS -m 2 http://127.0.0.1:18787/v1/settings"
adb -d shell "curl --noproxy '*' -fsS -m 3 'http://127.0.0.1:18787/v1/history/display/30d?day_offset_s=10800'"
```

On a development computer running the collector as a separate station or simulator, the default port is 8787.

```sh
curl -fsS http://127.0.0.1:8787/v1/state
curl -fsS http://127.0.0.1:8787/v1/history/24h
```

### Collector endpoints {#collector-endpoints}

| GET | Result |
| --- | --- |
| `/v1/state` | Current structured sample snapshot for all five channels, indices, clock state and cycle |
| `/v1/settings` | PM2.5 enablement and collector settings |
| `/health` | Collector, Wi-Fi, clock, MQTT and profile status |
| `/v1/history/24h` | 96 quarter-hour slots, before display corrections |
| `/v1/history/30d` | 30 calendar days, before display corrections |
| `/v1/history/display/24h` | 96 slots with measurement-time corrections |
| `/v1/history/display/30d` | Daily ranges with measurement-time corrections |

The `/health` response may contain an internal report token. Avoid logging or exposing the entire response. For example, on a computer with `jq` installed select the specific read-only fields needed for a diagnostic.

```sh
adb -d shell "curl --noproxy '*' -fsS -m 2 http://127.0.0.1:18787/health" \
  | jq '{status, polls, clock_available, clock_trusted, wifi_link, mqtt: (.mqtt | if . == null then null else {connected, error} end)}'
```

### Snapshot fields {#snapshot-fields}

The real snapshot includes the five keys `co2`, `pm25`, `temperature`, `humidity` and `tvoc` under `sensors`. Their base units are ppm, μg/m³, °C, %, and ppb respectively. A shortened example follows.

```json
{
  "version": 1,
  "simulated": false,
  "source": "direct",
  "cycle": 184,
  "now_ms": 1800000000500,
  "clock_available": true,
  "clock_trusted": true,
  "sensors": {
    "co2": {
      "status": "collecting",
      "powered": true,
      "unit": "ppm",
      "raw": 747.0,
      "value": 747.0,
      "sampled_ms": 1800000000000,
      "age_ms": 500,
      "period_ms": 2000,
      "stale_after_ms": 6000,
      "polls": 184,
      "failures": 0,
      "error": null
    }
  }
}
```

Use the `value` field when the channel is powered and collecting, the value and age are numeric and `age_ms < stale_after_ms`. Cached readings must expire based on their current age. `raw` is the underlying diagnostic sample. `sampled_ms` is the measurement timestamp in Unix milliseconds or `null` when unavailable. When the clock is unavailable, `now_ms` is zero. When the clock is untrusted, sample timestamps can be omitted as null. Avoid writing zero dates into history.

Channel states are `disabled`, `preparing`, `initializing`, `collecting`, `stale` and `abnormal`. Zero is a valid measurement. A `null` value represents a missing reading.

### History {#history}

Series are returned in `sensors.<key>` and the derived indices `indices.poa` and `indices.pmv`, ordered oldest to newest. Empty slots remain at their original positions.

- For `24h`, `step_ms` is 900000 and each element is a number or `null`.
- For `30d`, each element is an object with `min` and `max`, or `null`. A fixed offset query uses a step of 86400000 ms. The default daily grouping uses UTC+3.
- `start_ms` and `end_ms` mark the first and last interval starts; `now_ms` is the query time.
- Monthly queries accept one optional `day_offset_s` argument between −86399 and 86399, or a `day_starts_s` argument containing 31 comma-separated Unix-second midnight timestamps in chronological order, including the end boundary. The latter handles daylight-saving boundaries and returns `step_ms:null`.
- Display history reports `offsets_applied:true`. A pending history write can produce `history_pending:true`; retry later. Check the advertised `history_display`, `history_day_offset` and `history_day_starts` flags for compatibility.

### Collector errors {#collector-errors}

An error contains an `error` string such as `{"error":"clock_unavailable"}`.

| HTTP | Error | Meaning |
| --- | --- | --- |
| 400 | `bad_request` | Invalid request |
| 404 | `not_found` | Unknown endpoint or invalid history parameters |
| 405 | `read_only` | Method other than GET |
| 431 | `headers_too_large` | Headers exceed 4096 bytes |
| 503 | `clock_unavailable`, `history_unavailable` | The clock or stored history is unavailable |

The first byte must arrive within about 200 ms and headers within 750 ms. A stalled request may be closed.

## Web API authentication {#web-api-authentication}

On the LCD, enable web access in the [Web interface settings](./web). Open the private IPv4 address displayed on the device. HTTP transport has no encryption; use a trusted LAN. Keep the cookie and credentials private.

The API uses HTTP/1.1 on port 80. The `Host` header must match the configured address. JSON POST requests require exact `Origin: http://<device-IPv4>` (without a trailing slash), `Content-Type: application/json` and `Content-Length` in bytes.

GET requests have no body. Normal JSON command bodies are limited to 4096 bytes and headers to 8192 bytes; the parser accepts up to 48 header fields. It rejects duplicate headers and `Transfer-Encoding`. Maintenance file endpoints accept a separate binary MIME type and higher size limits described below.

| Method | Endpoint | Purpose |
| --- | --- | --- |
| GET | `/api/session` | Public session check, returning `signed_in`, `locale`, `initial` |
| GET | `/api/locale` | Public translations and supported settings |
| POST | `/api/login` | JSON containing `username` and `password`, issues session cookie |
| POST | `/api/logout` | Empty JSON object, ends current session |
| POST | `/api/password` | JSON containing `current` and new `password`, invalidates all sessions |

To check the public session endpoint from a computer in the same LAN, replace the example address with the current address shown on the CGS1. The request requires no password and does not create a session.

```sh
curl --http1.1 -fsS --noproxy '*' http://192.168.1.42/api/session
```

When standard credentials are still in use, login requires confirmation on CGS1 within 45 seconds. A custom password has at least 10 characters and at most 128 bytes and differs from the old password.

Authentication issues a `cgs1` cookie with `HttpOnly`, `SameSite=Strict` and `Path=/`. Sessions live in memory. At most four sessions are retained; a new fifth session removes the oldest. Expiry is 12 hours without activity or seven days total. Logout cancels the current session. Changing the password, disabling the web service, changing its listening IP or restarting the panel terminates sessions.

## Read-only web endpoints {#read-only-web-endpoints}

The following routes require an active session.

| GET | Response |
| --- | --- |
| `/api/settings` | Display, regional, sensor, weather, time and MQTT settings with `info` |
| `/api/info` | Build IDs, diagnostics, current operations and device information |
| `/api/samples` | Locale, sensor readings for display and raw sample diagnostics |
| `/api/status` | MQTT connection, profile revision and capabilities |
| `/api/history/24h/co2` | Example of a daily chart, 96 quarter-hour slots |
| `/api/history/30d/co2` | Example of a monthly chart, 30 daily slots |
| `/api/events/status` | Server-Sent Events of MQTT status |
| `/api/events/samples` | Server-Sent Events of samples |
| `/api/maintenance` | OTA state, diagnostic metrics and backup availability |
| `/api/backup` | JSON backup as a downloadable attachment |

The five history keys are `pm25`, `tvoc`, `co2`, `humidity` and `temperature`. There are no history query parameters in the web API. The panel calculates the time boundaries using its settings. The response contains `window`, `sensor`, `unit`, `next_ms` and `slots`. A slot contains two date/time label strings followed by zero, one or two points. A point contains a formatted value, a relative chart height from 0 to 1000 and a color. When the archive is pending, the response is `{"pending":true}`; read later.

The `/api/status` response exposes the broker state as `connected`, profile application as `pending` / `error`, profile `revision` as a string or null, and capabilities `report` and `qingping`. The server withholds the internal report token and saved MQTT password.

### Browser console examples {#browser-console-examples}

After logging in normally, developers can issue read-only same-origin requests in the browser's developer console. The browser sends the existing session cookie automatically. The example prints selected public fields without exposing a cookie or password.

```js
const read = async (path) => {
  const response = await fetch(path, { cache: 'no-store' })
  if (!response.ok) throw new Error(`HTTP ${response.status}`)
  return response.json()
}

const info = await read('/api/info')
console.log({ version: info.panelVersion, builds: info.versions, trial: info.trial })

const samples = await read('/api/samples')
console.table(samples.readings)

const status = await read('/api/status')
console.log({ connected: status.connected, revision: status.revision, pending: status.pending })

const maintenance = await read('/api/maintenance')
console.log({ ota: maintenance.ota.state, diagnostics: maintenance.diagnostics })
```

To observe a live status stream, close it after use.

```js
const events = new EventSource('/api/events/status')
events.onmessage = ({ data }) => {
  const { connected, pending } = JSON.parse(data)
  console.log({ connected, pending })
}
setTimeout(() => events.close(), 30_000)
```

The server sends an initial snapshot and checks for changes approximately every five seconds. A `ping` event is sent about every 15 seconds without changes. Only two SSE clients can be active at once. If unavailable, poll the matching GET about once every 15 seconds.

## Maintenance and updates {#maintenance-and-updates}

The maintenance routes require a normal web session. The owner confirms install and restore operations on the physical LCD even with a custom web password.

| Method and endpoint | Request | Success response |
| --- | --- | --- |
| GET `/api/maintenance` | No body | `ota`, `diagnostics`, `backup` |
| POST `/api/ota/upload` | Signed `.laota` bytes, up to 33,558,604 bytes | OTA status with `state:"ready"` |
| POST `/api/ota/install` | JSON such as `{"sequence":17}` | `{"ok":true}` after LCD approval and scheduling |
| GET `/api/backup` | No body | JSON attachment up to 512 KiB |
| POST `/api/restore` | Backup JSON as binary file bytes, up to 512 KiB | `{"ok":true,"inserted":42}`, where inserted is the number of added history quarters |

The two upload routes require `Content-Type: application/octet-stream`, exact `Content-Length` and the same Origin as other POST requests. Uploads are raw files; multipart and chunked uploads are unsupported. Only one maintenance operation runs at any moment. Upload reception has a 120-second deadline. Install and restore confirmation expires after 45 seconds. An approved install also checks power, battery charge, active session, package authenticity and space.

The OTA object contains `enabled`, `state`, `sequence`, `version` and `notes`. Valid states are `disabled`, `idle`, `ready`, `pending`, `trial`, `installed` and `rollback`. When unavailable, the state is disabled and sequence is zero. Candidate version and notes may be empty. Install is only scheduled when its response succeeds. Follow the persistent state after the restart; a lost HTTP response does not prove success or failure. See [updates](./ota) and [signing releases](./signing).

Diagnostics expose `uptimeSeconds`, `freeKiB`, `memoryKiB`, `batteryPercent`, `charging`, `renderer` and `cycles`. Missing numeric or Boolean data is null. On the stock kernel memory is derived from MemFree. The charging flag means external supply is available, including full battery. The renderer is Mali, CPU or a placeholder when unknown.

The [backup](./backup) is a private local history and settings file, without stored credentials, network configuration or signing keys. A restore merges missing history quarters and then applies supported settings. If settings fail after merging, the server reports a conflict. Check current settings before retrying. Repeated imports do not duplicate existing quarters.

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
| 409 | Conflict, outdated profile/sequence, unavailable operation, insufficient power, or partial restore |
| 422 | Unsupported values, malformed backup or invalid update package |
| 429 | Login attempt limit or existing confirmation request |
| 500 | Internal error, including failed writes |
| 503 | Request queue, maintenance operation or SSE slots busy, or unavailable data |
| 507 | Insufficient flash space for the update |

On a failed POST, read the status and actual values before retrying. A write may have completed even when its response was lost. For a recoverable session error, log in again from the web interface. See [troubleshooting](./troubleshooting).

## Source documents {#source-documents}

The following paths are relative to the source repository root.

| Path | Contents |
| --- | --- |
| `API.md` | Complete API field and route reference |
| `INSTALL.md` | USB installation and rollback |
| `docs/OTA.md` | Update format, signature and recovery |
| `HARDWARE.md` | CGS1 hardware and storage |
| `panel/docs/WEB.md` | Web UI and authentication design |
| `panel/docs/GPU.md` | GPU tests and renderer |
| `station/docs/MQTT.md` | MQTT protocol and Home Assistant |
| `station/docs/APPLIANCE.md` | Startup, supervision and servicing |
| `docs/LOCAL_AIR.md` | Local Air and stock firmware comparison |
| `PLAN.md` | Development tasks and pending tests |
