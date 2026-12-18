---
title: Web API authentication and reads
description: HTTP requests, web sessions, read-only API routes, browser examples and Server-Sent Events.
---

[← HTTP API](../reference.md)

# Web API authentication and reads {#web-api-authentication}

On the LCD, enable web access in the [Web interface settings](../web.md). Open the private IPv4 address displayed on the device. HTTP transport has no encryption; use a trusted LAN. Keep the cookie and credentials private.

The API uses HTTP/1.1 on port 80. The `Host` header must match the configured address. JSON POST requests require exact `Origin: http://<device-IPv4>` (without a trailing slash), `Content-Type: application/json` and `Content-Length` in bytes.

GET requests have no body. Normal JSON command bodies are limited to 4096 bytes and headers to 8192 bytes; the parser accepts up to 48 header fields. It rejects duplicate headers and `Transfer-Encoding`. Maintenance file endpoints accept a separate binary MIME type and [higher size limits](./maintenance.md#maintenance-and-updates).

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

See [web API error codes](./maintenance.md#web-api-errors) when a request fails.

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
