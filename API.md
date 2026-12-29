# Qingping CGS1 API reference

Reference for the standalone firmware from this repository as of December 17, 2026. It covers the [air-service collector](#air-service-collector), the [air-display web panel](#air-display-web-panel), and [MQTT](#mqtt). The collector API version is part of the path. The web panel API serves the built-in interface and may change along with it.

| Task | Where to go | Access |
| --- | --- | --- |
| Get processed readings on the CGS1 itself | `GET http://127.0.0.1:18787/v1/state` | Inside the device, read-only |
| Build a chart like the one on the LCD | `GET /v1/history/display/24h` or `/v1/history/display/30d` | Same collector |
| Send readings to Home Assistant or another computer | [MQTT](#mqtt) through a configured broker | Per broker rules |
| Read diagnostics and change settings over Wi-Fi | `http://<device IPv4>/api/…` | Enable on the LCD, sign in, keep the cookie |
| Test a client on a Mac without the device | [Simulator and web preview](#testing-without-a-device) | Two independent processes on the Mac |

**For widget authors.** In standalone mode, the address `127.0.0.1` refers to the CGS1. The web panel does not expose `/v1/state` or the collector archive directly. After sign-in, it serves the chart for the selected sensor through `/api/history/{period}/{sensor}`. Its `/api/samples` contains raw samples and readings for the summary. For current values on the home network, use MQTT. The `/api/preview` method shows the saved screensaver.

## air-service collector

The address in [standalone mode](station/src/supervisor/appliance/mod.rs) is `http://127.0.0.1:18787`. When run separately with `--station`, the default port is 8787. The server does not check a password. By default, it listens only on the loopback interface. It accepts GET over HTTP/1.0 or HTTP/1.1, returns UTF-8 JSON, and closes the connection.

From a computer with the CGS1 connected over USB, you can run a request inside the device via ADB. The commands only read data.

```sh
adb -d shell "curl --noproxy '*' -fsS -m 2 http://127.0.0.1:18787/health"
adb -d shell "curl --noproxy '*' -fsS -m 2 http://127.0.0.1:18787/v1/state"
adb -d shell "curl --noproxy '*' -fsS -m 3 'http://127.0.0.1:18787/v1/history/display/30d?day_offset_s=10800'"
```

### GET /v1/state

A single snapshot of five channels. Abbreviated example with one sensor and placeholder values.

Collector, simulator and panel share the [version 1 reading contract](core/sensors/src/state.rs). The collector serializes complete readings. The panel decodes the JSON envelope once before the live cache and uses typed samples for display, diagnostics, timers and expiry. The version, numeric `now_ms` and `sensors` object identify a valid envelope. Missing channels and invalid optional metadata are treated as unavailable. Older packets may omit `cycle` (the panel falls back to the CO₂ poll count), startup duration or the history capability flags. Unknown sensor statuses are treated as abnormal.

```json
{
  "version": 1, "simulated": false, "source": "direct", "cycle": 184,
  "now_ms": 1800000000500, "clock_available": true, "clock_trusted": true,
  "history_day_offset": true, "history_day_starts": true, "history_display": true,
  "sensors": {
    "co2": {
      "status": "collecting", "powered": true, "unit": "ppm",
      "raw": 747.0, "value": 747.0, "sampled_ms": 1800000000000,
      "age_ms": 500, "period_ms": 2000, "stale_after_ms": 6000,
      "remaining_ms": 0, "polls": 184, "failures": 0, "error": null
    }
  },
  "indices": { "poa": 85, "pmv": 0 }
}
```

| Key in `sensors` | Measurement | Base unit |
| --- | --- | --- |
| `co2` | Carbon dioxide | ppm |
| `pm25` | PM2.5 particulate matter | μg/m³ |
| `temperature` | Temperature | °C |
| `humidity` | Relative humidity | % |
| `tvoc` | Volatile organic compounds | ppb |

For display, use `value` when `powered == true`, `status == "collecting"`, the value and age are numeric, and `age_ms < stale_after_ms`. Each channel has its own expiry. Add the time since the snapshot was received to the age of a cached sample. Zero is valid, and `null` means no data.

- `value` is the processed result before user display offsets. `raw` is the original sample for diagnostics. LCD units do not change the API format.
- `status` takes `disabled`, `preparing`, `initializing`, `collecting` (measuring), `stale`, or `abnormal` (fault).
- `sampled_ms` is the sample time in Unix milliseconds or `null`. `age_ms` is the age in milliseconds or `null`. `period_ms` is the polling period. `remaining_ms` is the remaining warm-up time. `startup_ms` with the full startup duration and `pm25_run` with the PM2.5 power-on count may also be present.
- `pm25_paused:true` in `sensors.pm25` means the [night schedule](station/docs/APPLIANCE.md#pm25-night-mode) switched the sensor off. The field is omitted otherwise.
- `co2_service` reports [CO₂ calibration](station/docs/APPLIANCE.md#co2-calibration-and-abc) progress, and `tvoc_reset_run` the last accepted [TVOC reset](station/docs/APPLIANCE.md#tvoc-reset). `co2_service` is absent when the CO₂ driver does not support calibration. Older collectors omit both.
- `polls`, `failures`, `error` are channel diagnostics. After an isolated error, the previous fresh sample may still be available. `cycle` refers to the collector as a whole.
- `indices.poa` is calculated from CO₂, and `indices.pmv` from the temperature and humidity pair. A missing index is `null`. [Index calculation](station/src/sensors/indices.rs).
- `now_ms` is the snapshot time in Unix milliseconds. With `clock_available:false`, it equals 0. With `clock_trusted:false`, the collector hides `sampled_ms`. Live readings keep the relative age. Do not write a zero date to history.
- `time_sync`, when present, takes `off`, `checking`, `synced`, `unavailable`, `conflict`, or `failed`. `time_sync_source` and `time_sync_error` specify the source and failure reason. Check the network sync result and clock trustworthiness separately. `rtc_saved` appears once a date was set in this session and tells whether it also reached the hardware clock.

### GET /v1/settings

```json
{"version":1,"simulated":false,"settings":{"pm25_enabled":true,"period_ms":2000}}
```

`pm25_enabled` means the channel is allowed. Check its readiness in `/v1/state`. `period_ms` here is taken from CO₂. Settings are changed through the panel.

### GET /health

Check the `status` field even on HTTP 200. Possible values are `starting` before polling begins, `degraded` for a stale or faulty channel or untrusted clock, and `ok` during normal operation. A disabled PM2.5 alone does not cause `degraded`.

| Fields | Meaning |
| --- | --- |
| `simulated`, `polls`, `wifi_link` | Mode, CO₂ poll count, wlan0 interface state. A link to the access point does not guarantee broker access |
| `clock_available`, `clock_trusted`, `time_sync`, `time_sync_source`, `time_sync_error` | Clock and network sync, as in the snapshot |
| `history_error` | The database refuses history writes. Measurements go on, and unsaved quarters wait in memory |
| `compensation` | Humidity and self-heating compensation diagnostics or `null` |
| `mqtt_source`, `mqtt_revision` | `profile`, `cli`, or `unavailable`. The revision here is a number or `null` |
| `mqtt_profile_pending`, `mqtt_profile_error`, `mqtt_qingping` | Pending apply, profile error, Qingping format support |
| `mqtt` | `null` or an object with `id`, `port`, `ha_discovery`, `connected`. `error`, `format`, and the internal `report_token` may also be present |

Do not publish the full `/health` response in integration logs. For a one-off report via the browser, use `/api/report` with the profile revision.

### History

| GET | Contents of one series |
| --- | --- |
| `/v1/history/24h` | 96 points at 15 minutes each, before display offsets |
| `/v1/history/30d` | 30 calendar days before display offsets |
| `/v1/history/display/24h` | 96 points with the offsets in effect at measurement time |
| `/v1/history/display/30d` | Daily ranges with the same offsets applied |

Series are in `sensors.<key>` and `indices.poa`, `indices.pmv`, oldest to newest. Indices are computed before offsets in both variants. In `24h`, an element is a number or `null`. In `30d`, it is an object of the form `{"min":450,"max":980}` or `null`. Gaps keep their position in the array.

The display and simulation responses for `30d` also include `band_counts` when available. Each metric has 30 arrays of seven quarter-hour counts, ordered from the lowest reading band to the highest and padded with zeros. For example, `band_counts.co2[29]` of `[7,29,0,0,0,0,0]` means seven green and 29 yellow readings today. Missing samples do not count. A metric without readings can be absent. The two PM2.5 scales use `pm25` and `pm25_cn`. See the inclusive upper bounds in the [sensor registry](docs/SENSORS.md#what-the-registry-holds). Older collectors can return extrema alone.

For temperature, humidity, PMV and POA, the same responses include `daily_averages` keyed by metric. Each array holds 30 arithmetic means in native units, computed from the valid 15-minute samples used for that day’s extrema. Index averages can be fractional. A day without samples is `null`, and an entirely missing channel can be omitted.

- `window` is `24h` or `30d`. `start_ms` and `end_ms` are the starts of the first and last intervals. `now_ms` is the request time. For a fixed step, an element's timestamp equals `start_ms + i × step_ms`. The last element is the latest quarter-hour boundary or the current calendar day.
- `step_ms` equals 900000 or 86400000. Without parameters, the monthly request groups by UTC+3 and returns `default_day_offset_s:10800`.
- Both `30d` routes accept one parameter. `?day_offset_s=-18000` sets the offset in seconds from −86399 to 86399. The response will include `day_offset_s`.
- For daylight saving changes, pass `?day_starts_s=` and 31 non-negative integer Unix timestamps **in seconds**, separated by plain commas without spaces. These are local midnights in UTC, including tomorrow's. Adjacent boundaries are 20–28 hours apart, the whole range is up to 31 days, and the current moment falls in the last interval. The response has `step_ms:null` and the boundaries in `day_starts_s`.
- The `display` variant returns `offsets_applied:true`. If a write is still pending, `history_pending:true` may appear. Retry the read later. For compatibility with an older collector, check the `history_display`, `history_day_offset`, and `history_day_starts` flags in the snapshot.

### Collector errors

The error body has a single key, for example `{"error":"clock_unavailable"}`.

| HTTP | `error` | Cause |
| --- | --- | --- |
| 400 | `bad_request` | Malformed request line |
| 404 | `not_found` | Unknown path or invalid history parameters |
| 405 | `read_only` | Method other than GET |
| 431 | `headers_too_large` | Headers did not fit in 4096 bytes |
| 503 | `clock_unavailable`, `history_unavailable` | No date or the archive could not be read |

If sending the request is delayed, the connection may close without a response. The first byte must arrive within 200 ms, and the full headers within 750 ms. [HTTP server](station/src/server/api.rs) · [Device routes](station/src/server/physical/mod.rs) · [Snapshot](station/src/live/feed.rs) · [Archive](station/src/history/archive.rs).

## air-display web panel

On the LCD, open **Settings → Web interface → Wi-Fi access**. Use the `http://<device IPv4>` address from the display or scan the QR code next to it. Traffic is unencrypted, so open the interface only on a trusted network. [Sign-in procedure](panel/docs/WEB.md#logging-in-and-out).

### Request rules

- HTTP/1.1 without TLS on port 80. `Host` must match the server address, without port 80. Regular POST commands require `Origin: http://<IPv4>` without a trailing slash and `Content-Type: application/json` without extra parameters. Send `{}` even for an empty command.
- Send `Content-Length` in bytes. The maximum is 4096 bytes for a regular command body and 8192 bytes for headers. File exceptions are listed in the [maintenance section](#maintenance). GET has no body. Repeated headers and `Transfer-Encoding` are rejected.
- Sign-in issues the `cgs1` cookie with `HttpOnly`, `SameSite=Strict`, `Path=/`. Send it with every protected request. The server keeps up to four sessions in memory. Sessions expire after 12 hours of inactivity and at most 7 days after sign-in. A fifth session evicts the first. A server restart ends all sessions.
- All methods below return HTTP 200 and JSON on success, except SSE streams with the `text/event-stream` type. Errors usually contain `{}`. The client must check the HTTP status code.

### Sign-in and session

The first three routes are available without a session. The rest require sign-in.

| Method and path | POST body | Response and action |
| --- | --- | --- |
| GET `/api/session` | — | `signed_in`, `locale`, `initial`. Checks sign-in without a 401 error |
| GET `/api/locale` | — | `locale`, the `words` dictionary, the `zones` time zone list, the `cities` city indices, the `weatherProviders` weather catalog, the `saverDelays` and `offDelays` intervals, the `limits` offset limits, and `sensors`: for each card in order its `key`, localized `name`, stored `unit`, `offsetUnit`, `offsetLimit` and whether `percentOffset` is allowed, from the [sensor registry](docs/SENSORS.md) |
| POST `/api/login` | `{"username":"root","password":"…"}` | `locale`, `initial`, and a `Set-Cookie` header. While the password is still the initial one, sign-in must be allowed on the LCD within 45 seconds |
| POST `/api/logout` | `{}` | `{}`, the current cookie is removed |
| POST `/api/password` | `{"current":"…","password":"…"}` | `{}`, all sessions are closed. The new password must differ from the old one, at least 10 characters, at most 128 bytes |

### Reading and events

| GET | What is returned |
| --- | --- |
| `/api/settings` | Objects `display`, `regional`, `sensors`, `weather`, `time`, `mqtt`, `info`. If the profile cannot be read, `mqtt` may be `null`. Saved passwords, URLs, and weather provider API keys are not returned |
| `/api/info` | Device information, diagnostics, and current operations. `local` supplies the display date and minute when available, `second` the seconds within that minute. `panelVersion` is the air-display version, `versions` is a pair of identifiers [air-service, air-display] or `null`. Same structure as the `info` field in settings |
| `/api/forecast` | Current cached forecast or `null`. City, optional UV, hourly time, temperature and AQI, daily dates, lows, highs and optional AQI ranges. Times use the city clock, temperatures use the panel units. |
| `/api/resources` | CPU history (60 one-second slots), per-core load, memory and /data capacities (free and total KiB). Missing values are null. |
| `/api/resources/processes` | Same snapshot plus process names, CPU percent and resident MiB. Processes are null until sampled. Poll once per second while visible. Sampling expires after three seconds without a request. |
| `/api/samples` | `locale`, the `samples` and `readings` arrays. Each sample in `samples` has `raw`, `age` in milliseconds, `polls`, `failures`. Any of these fields may be `null` |
| `/api/status` | MQTT state and service capabilities. Example below |
| `/api/events/status` | SSE with `/api/status` snapshots |
| `/api/events/samples` | SSE with `/api/samples` snapshots |
| `/api/history/24h/{sensor}` | 96 intervals of 15 minutes with readings in display units |
| `/api/history/30d/{sensor}` | 30 calendar days with maximum and minimum |

For the chart, choose one of the keys `pm25`, `tvoc`, `co2`, `humidity`, or `temperature`. For example, `GET /api/history/24h/co2`. Query parameters are not accepted. The panel determines day boundaries itself and validates the collector response using the LCD rules. If a write is incomplete, the response contains `{"pending":true}`. Retry the request after two seconds. If the clock is unavailable, a read fails, or the handler is busy, it returns 503.

A successful response contains `window`, `sensor`, `unit`, the time until the next interval `next_ms`, and the `slots` array from oldest to newest intervals. The first two elements of each row are the full and short time or date labels. For a gap, the row ends after them. Next comes one point per quarter hour or two points per day (maximum, minimum). A point is an array of the reading string, a height from 0 to 1000 relative to the chart range, and the color `#RRGGBB`.

The `readings` element contains the `display` string with offsets and display units applied, the `unit` unit, the localized rating or state `label`, the zero-based rating index `active`, and the `bands` scale. Each scale row contains an inclusive upper bound in display units, a color in `#RRGGBB` format, and a localized caption. The last row has a `null` bound. When a reading is missing, `display` and `active` are `null`. The rating is computed before rounding.

**Array order** of `samples`, `readings`, `sensors.offsets`, `limits` and the `/api/locale` `sensors` is the same. Indexes 0 through 4 correspond to `pm25`, `tvoc`, `co2`, `humidity`, `temperature`. The collector uses named fields.

The main `info` fields are grouped by task.

| Task | Fields |
| --- | --- |
| Device and time | `about` and `languages` are arrays of pairs, `versions`, `trial`, `locale`, `local` in `YYYY-MM-DD HH:mm` format or `null`, `recover` |
| Sensors | `samples`, `pm25` indicates whether the channel can be toggled. The current state is in `settings.sensors.pm25` |
| Files and one-time send | `canCheck`, `checking`, `check`, `sending`, `report`. Text messages depend on the language |
| Wi-Fi | `wifiBusy`, `wifiError`, `readOnly`, `networks`. Each network has `ssid`, `signal`, `security`, `label`, `saved`, `away`, `connected`, `supported`. `away` marks a saved network that the last scan did not find |

Example of `GET /api/status` in the local web preview.

```json
{"connected":false,"demo":true,"error":null,"locale":"ru","pending":null,"qingping":true,"report":false,"revision":null,"source":"profile"}
```

`connected` shows the broker connection, `report` shows whether a one-time send is available, and `qingping` shows format support. `pending` and `error` relate to applying the profile. Here `revision` is a string or `null`. Compare it with `settings.mqtt.revision`. Saving the file and connecting to the broker happen separately.

The SSE stream sends the first snapshot immediately, then full snapshots on changes. Checks run about every 5 seconds. When nothing changes, `event: ping` with `data: {}` arrives about every 15 seconds. The server allows two concurrent streams. If the connection drops, check the session. If both streams are busy, you can poll the corresponding GET every 15 seconds.

### Changing display, sensor, and region settings

For each change, read `GET /api/settings`, copy the **entire object of the relevant section** into `before` and `after`, and change the needed fields only in `after`. Send both objects in one POST. The `before` check prevents overwriting edits made on the LCD and in other tabs.

| POST | Section | Result |
| --- | --- | --- |
| `/api/display` | `display` | Object with the updated `display` |
| `/api/sensors` | `sensors` | Object with the updated `sensors` |
| `/api/regional` | `regional` | `regional`, `info` and `weather`. When restoring the date, `review:true` is added |

Custom time servers are changed separately. `POST /api/time` accepts `{"before":[...],"servers":[...]}`. `time.defaults` from `/api/settings` lists the public servers the station queries after DHCP while the custom list is empty. In `before`, pass the `time.servers` list from `/api/settings`, and in `servers`, up to three hostnames or IPv4 addresses without a port. Local network servers are allowed. An empty list restores servers from DHCP, then public ones. The response is `{"time":{"servers":[...]}}`. A stale `before` returns 409, an invalid address or duplicate returns 422.

**POST `/api/calibration`** accepts `{"sensor":"co2"}` or `{"sensor":"tvoc"}` and returns the updated `info` snapshot. It opens the corresponding page on the LCD. The owner starts and confirms the operation there. A busy panel or missing capability returns HTTP 409. In `info` and `/api/samples`, `calibration.co2` and `calibration.tvoc` are localized status strings or `null` when unsupported.

Example using a fresh settings response to enable the battery percentage. Send the resulting JSON to `POST /api/display`.

```js
const before = settings.display;
const body = JSON.stringify({ before, after: { ...before, percent: true } });
```

- **Display.** `wrap` enables circular swiping. `effect` indexes `effects` in the locale response. Preserve `hidden_cards` here and edit it through `/api/sensors`. Keep `saver_options` when changing unrelated fields. `automatic` enables auto-brightness, `manual` ranges from 20 to 1000. `saver` is 0 for analog clock, 1 for flip clock, 2 for flip clock with readings, or 3 for Eyes. `saver_min` accepts 1, 5, 10, 15, 30, and `adapter_min` and `battery_min` accept 5, 15, 30. All three allow 99999 ("Never"). For night mode `night`, set `from` and `to` in minutes from midnight, 0–1439. In `units`, the `china` and `fahrenheit` fields are booleans, and `tvoc` accepts `MgM3`, `Ppb`, `Ppm`.
- **Sensors.** `pm25` enables the channel. `night` enables night measurements. `interval` indexes `pm25Intervals` in the locale response. With `own_night`, `from` and `to` are minutes since midnight (0–1439). Otherwise the display schedule applies. `abc` controls automatic CO₂ calibration when available. Leave it unchanged when null. At least one of the five `hidden_cards` entries must be false. `offsets` holds five objects of the form `{"milli":-500,"percent":false}`. This is −0.5 in base units, in percentage points for humidity. Absolute limits in base units, in order, are 999, 2187, 9999, 100, 60, as `max_offset` in the [sensor registry](docs/SENSORS.md) gives them. With `percent:true`, the offset is relative, from −100000 to 100000 thousandths of a percent. Temperature allows only absolute offsets. [Offset rules](core/offsets/src/lib.rs).
- **Region.** Choose `locale` from `info.languages` and `zone` from `/api/locale`. Pass `location` (a city key or `null`), `h24`, `automatic`, and the existing `correction`. The `place` field with an ID and name pair can be kept for a previous location found on the LCD. When choosing a city from the built-in catalog, remove `place` from `after`.
- **Manual time.** With `after.automatic:false`, you can set `"local":[2026,12,17,14,30]` alongside `before` and `after`. For a repeated hour, `"second":true` selects the later occurrence. Nonexistent local time is rejected. If the clock lost the date and `info.recover:true`, changes in `after` are saved first, then the time waits for confirmation. With `review:true`, finish the recovery on the LCD.

### MQTT and sending readings

**POST `/api/mqtt`** accepts a flat profile. Take `revision` from `settings.mqtt` as a string. Remove the response field `has_password`. Writing is available when `status.source == "profile"`.

```json
{"revision":"1","enabled":false,"host":"192.168.1.20","port":1883,"suffix":"cgs1","format":"local_air","discovery":true,"username":"","password":""}
```

- `host` is a private IPv4 or loopback address, `port` is 1 to 65535. Ports 8787 and 18787 are reserved for loopback. `suffix` allows 1–24 characters from `a-z`, `0-9`, `_`, except the `sim_` prefix.
- `format` accepts `local_air` or `qingping`. Check support for the latter via `/api/status`. Discovery works in Local mode.
- Username and password are set as a pair, up to 64 and 128 bytes respectively. Two empty strings mean an anonymous connection. If the address, port, and username are unchanged, you can omit `password` or pass `null` to keep the existing secret.
- The response contains the updated public `mqtt` profile and `synced`, the result of syncing the write to disk. Check that the profile was applied with a separate `GET /api/status` request.

**POST `/api/report`** with body `{"revision":"1"}` queues a one-time send using the current revision. Sending must be available and the revisions must match. The response has the `info` structure. Watch `sending` and `report` in `GET /api/info`.

### Weather sources

**Catalog.** When the page opens or the language changes, the browser requests `GET /api/locale` and receives `weatherProviders` from the [catalog shared with the LCD](panel/src/weather_provider.rs). Use the array order. The `kind` field sets the identifier, and `label` is the caption in the selected language. The `city`, `keyed`, and `currentOnly` flags indicate whether city coordinates and an API key are required and whether the source is limited to current weather. Omitted flags are treated as false. For the `custom` item, capabilities depend on the response format. Pricing and chart support are listed in the [provider table](panel/README.md#providers-and-access-terms).

**Selection.** Besides `revision`, for `off`, `open_meteo_direct`, `met_norway`, and `wttr`, pass only `kind`. Validation and saving are handled by the same editor as on the LCD. If the settings screen for another source is open on the LCD, the server returns 409. If the source is already active, validation completes immediately. For the `custom` item, pass `local` for a forecast in the panel format or `json` for current values by paths. They share one profile and URL. Legacy `open_meteo` profiles are shown as Open-Meteo, and selecting it again enables the direct connection.

1. Get `weather` from `/api/settings` and copy the `revision` string. `kind` is the active source, and `saved` is the list of sources with a saved profile. `city` is the name of the selected city, or `null` if the city has no coordinates. For JSON, the previous fields remain: `configured` shows whether a profile exists, `active` shows whether it is in use, and `fields` contains the paths. Saved URLs and API keys are not returned.
2. **POST `/api/weather`** starts validation. The response is `{"ticket":"…"}`. The `kind` field defaults to `json`. To keep the saved URL or key of the same source, omit `url` or `api_key`. For `json`, pass `url` and `fields`. For `local`, only `url` is required. For `weather_api`, `open_weather`, `visual_crossing`, and `pirate_weather`, only `api_key` is required, up to 128 characters from `A-Z`, `a-z`, `0-9`, `-`, `_`, `.`. Weather is requested for the panel's city. Extra fields return 422. If no city is selected, the response is 424.
3. **POST `/api/weather/result`** with body `{"ticket":"…"}` returns `{"pending":true}` while validation is in progress. Repeat with a pause, within 30 seconds of the ticket being issued. A successful final request **saves and activates** the source. The response contains `pending:false` and `weather`. The ticket is single-use after completion. On error, the previous source remains active.

The key is stored separately for each provider. The `saved` field lists only configured profiles with keys or URLs. Get the full catalog from `weatherProviders`. For Visual Crossing and Pirate Weather, validation requires 24 consecutive hours and a daily forecast for the selected city.

```json
{"revision":"<from settings.weather.revision>","kind":"visual_crossing","api_key":"<key>"}
```

Example of the first request for a server that returns `{"current":{"temperature":-3,"aqi":42},"city":"Moscow"}`.

```json
{
  "revision":"<from settings.weather.revision>",
  "url":"https://example.org/weather.json",
  "fields":{"temperature":"current.temperature","aqi":"current.aqi","uv":"","sky":"","name":"city"}
}
```

URL up to 512 bytes, HTTPS or HTTP to a private IPv4 or loopback address. The `{lat}` and `{lon}` substitution pair is allowed when a city is selected. Specify all five `fields` strings, up to 96 bytes each. Dot paths and JSON Pointer are supported. Temperature is required (−100…70 °C). The other paths can be left empty. When filled in, the expected values are US AQI 0–500, UV 0–30, a supported WMO weather code, and a location name. [Response parsing](panel/src/app/forecast/providers.rs).

### Wi-Fi and system actions

**POST `/api/wifi`** returns `info`. Wait for `wifiBusy:false` in `/api/info`, then check `wifiError` and `networks`. With `readOnly:true`, only scanning is available. Changing networks may drop the current session. The new address is shown on the LCD.

| Example body | Action |
| --- | --- |
| `{"action":"scan"}` | Refresh the network list |
| `{"action":"saved","ssid":"Home"}` | Connect to a saved network |
| `{"action":"connect","ssid":"Home","security":"Wpa2","password":"<password>","hidden":false}` | Connect with the specified parameters |
| `{"action":"forget","ssid":"Home"}` | Delete a saved network |

The SSID is 1–32 bytes. With `hidden:false`, the name and security type must match the scan result. For `Open`, the password is empty. For `Wpa` and `Wpa2`, 8–63 printable ASCII characters or 64 hexadecimal digits are allowed. Rely on `supported` from the network list.

| POST | Body | Result |
| --- | --- | --- |
| `/api/verify` | `{}` | Starts a check of local files, response `info`. Check `canCheck`, `checking`, `check` |
| `/api/preview` | `{}` | Shows the saved screensaver on the LCD, response `info` |
| `/api/reset` | `confirm:true`, `forgetWifi:true` and the full current `display`, `regional`, `sensors` objects at the top level | Restores Local Air defaults, forgets all Wi-Fi networks, clears MQTT and web credentials, disables web access and opens setup. Keeps measurement history and sensor calibration. Response `{}` |
| `/api/stop` | `{"confirm":true}` | Disables web access and ends all sessions. Response `{}`. Re-enable on the LCD |

The new reset contract requires explicit consent to forget Wi-Fi. A client using the earlier display-only request receives HTTP 422. Reset returns HTTP 503 when the Wi-Fi lock is busy, an update is being installed or tested, or the supervisor lacks recovery support. If the connection drops, check the device screen. A [recorded reset](panel/README.md#interrupted-settings-reset) can finish at the next Local Air startup.

### Web panel errors

| HTTP | What to check |
| --- | --- |
| 400 | HTTP format, Host, Origin, body type and size, login form or password JSON |
| 401 | No session, the session expired or was closed before the panel processed the request, or the login credentials are invalid |
| 403 | Login was rejected, the LCD wait timed out, or the current password is wrong when changing it |
| 404 | No such route or path and method combination |
| 408 | The upload stopped for 30 seconds or took more than 120 seconds |
| 409 | Settings changed, the LCD is busy, the operation is unavailable, or the ticket is stale. Reread the state and compare it with your draft |
| 422 | Invalid fields, out-of-range values, a disallowed action, or the weather source failed validation |
| 424 | The weather source needs a city, and none is selected |
| 429 | Login attempt limit reached, the operator denied two requests from this address or did not answer them, or a confirmation is already pending. Wait before retrying |
| 500 | Internal error, including a profile write error |
| 503 | A password check is already in progress, the panel queue is busy, or the SSE stream limit has been reached. When signing in or changing the password, wait for the previous operation to finish |
| 507 | Not enough free space for the update |

If a POST was interrupted, read the current state first. Do not automatically retry a reset, an MQTT publish, or a network change.

[Routes and SSE](panel/src/web/http.rs) · [Sessions](panel/src/web/auth.rs) · [Settings](panel/src/web/settings.rs) · [LCD actions](panel/src/web/panel.rs) · [Weather](panel/src/web/weather.rs).

## MQTT

For Home Assistant, enable publishing to your home broker in the MQTT section. In **Local** mode with the `cgs1` suffix, the topic root is `local-air/device/local_air_cgs1`. A different suffix changes the last segment. The device publishes the five channel keys from `/v1/state` plus `illuminance` in lux (`lx`). The BH1721 reading is independent of LCD brightness and has no history channel.

| Topic relative to root | Data |
| --- | --- |
| `availability` | `online` or `offline` for the process, QoS 1, retain |
| `co2/availability` | Availability of the specific channel, QoS 1, retain |
| `co2/state` | Fresh sample without user corrections. QoS 0 when automatic, QoS 1 when manual, no retain |
| `illuminance/availability` | `online` for a valid dated BH1721 reading, otherwise `offline`. QoS 1, retain |
| `illuminance/state` | Ambient light in lux. Same payload shape and QoS as `co2/state`, with `"unit":"lx"` |

```json
{"simulated":false,"sampled_ms":1800000000000,"unit":"ppm","value":747.0}
```

Check both availability levels. During warm-up, when disconnected, with a stale sample, or with an unreliable date, numeric messages are skipped. After subscribing, wait for the next fresh sample. A manual publish may repeat an old timestamp. Home Assistant Discovery is available for adding entities automatically.

In **Qingping** mode, the topic is `qingping/<MAC>/up`, with the MAC in uppercase without colons. The payload with `"type":"12"` contains `sensorData` and the time in Unix **seconds**. When available, `sensorData[0].illuminance.value` gives the ambient light in lux as a Local Air extension. QoS 1, no retain. This mode has no Discovery and no Local availability topics. Control commands and history delivery over MQTT are not implemented. The broker connection does not use TLS. [MQTT formats and examples](station/docs/MQTT.md).

## Testing without a device

### Collector simulator

From the repository root, run this in a separate terminal on a Mac.

```sh
(cd station && cargo run --locked --offline -- --simulate --scenario warm --duration 90)
```

For 90 seconds, you can read the snapshot and history from another terminal.

```sh
curl -fsS http://127.0.0.1:8787/v1/state
curl -fsS http://127.0.0.1:8787/v1/history/24h
```

The [simulator](station/docs/SIMULATION.md) supports `/health`, `/v1/state`, `/v1/settings`, `/v1/history/24h`, and `/v1/history/30d`. Time is virtual, counted from the start of the scenario, with `simulated:true`. The set of service fields differs. The `display` variants and calendar parameters return 404 here.

### Web preview

Run `make web-preview` from the root. The [local example](panel/examples/web_preview.rs) uses a temporary profile, simulates sign-in confirmation, and does not connect to the broker. It generates five demo readings and both history periods with gaps, and it does not receive data from a separately running simulator.

The commands below are intended **for the local demo only**. On a real CGS1, use its address and your own sign-in credentials.

```sh
(
  set -eu
  base=http://127.0.0.1:18080
  jar=$(mktemp)
  trap 'unlink "$jar"' EXIT
  curl -fsS --http1.1 -c "$jar" -H "Origin: $base" \
    -H 'Content-Type: application/json' --data '{"username":"root","password":"root"}' \
    "$base/api/login"
  curl -fsS --http1.1 -b "$jar" "$base/api/settings"
  curl -fsS --http1.1 -b "$jar" -H "Origin: $base" \
    -H 'Content-Type: application/json' --data '{}' "$base/api/logout"
)
```

## Maintenance

All methods require an active session. File uploads need the same `Origin`, an exact `Content-Length`, and `Content-Type: application/octet-stream`. The body contains only the file bytes. Multipart and chunked uploads are not supported. A refusal can come before the whole file is sent. The panel then goes on reading the file for up to 60 seconds, or 15 without a valid session, so that the client gets the status.

| Method | Body | Response |
| --- | --- | --- |
| GET `/api/maintenance` | — | `ota` with `enabled, state, sequence, version, notes` fields, the [`online`](#online-updates) object, `updatesOnBattery`, `backup` availability, and a `diagnostics` object |
| POST `/api/ota/upload` | [Signed package](docs/OTA.md) up to 33,558,604 bytes | OTA status. `ready` on success |
| POST `/api/ota/install` | JSON `{"sequence":17}` | After confirmation on the LCD, `{"ok":true}`. Installation is scheduled |
| POST `/api/ota/online` | JSON `{"enabled":true}` | Turns the daily check on or off. The `online` object |
| POST `/api/ota/check` | `{}` | `{"ok":true}` once a check is queued |
| POST `/api/ota/download` | JSON `{"sequence":17}` with `online.offer.sequence` | `{"ok":true}` once the download is queued |
| GET `/api/backup` | — | JSON file with settings and history, up to 512 KiB |
| GET `/api/debug-log` | — | The debug log as `local-air-debug.log` text, all processes merged by time, up to 768 KiB. 404 off the device. `journalKiB` in the diagnostics of `/api/maintenance` gives its size |
| POST `/api/restore` | Binary upload of a JSON file up to 512 KiB | After confirmation on the LCD, `{"ok":true,"inserted":42}` and the number of 15-minute intervals added |

### Online updates

`online` has `enabled` (the daily check), `checking`, `downloading`, `downloadFailed`, `checked` (Unix seconds of the last finished operation, 0 before the first), `result`, `sequence` and `offer`. `result` is `available`, `current`, `staged`, `downloaded`, `busy`, `network`, `invalid`, `storage`, or an empty string before the first check. `offer` is `null` or the `sequence`, `version` and `notes` of the release that can be downloaded. Checks and downloads run in the background: poll `/api/maintenance`. A downloaded release appears in `ota` as `ready`. A check or download returns 409 while another one runs, when updates are disabled, or when `sequence` is not the one offered.

`updatesOnBattery` is `true` when an update may be installed without external power. The battery needs at least 50% either way.

### States and errors

Update states are `disabled`, `idle`, `ready`, `pending`, `trial`, `installed`, and `rollback`. The session is lost after a restart. Diagnostics return `uptimeSeconds`, `freeKiB`, `memoryKiB`, `batteryPercent`, `charging` (external power present, including when fully charged), `renderer`, `displayHeld`, and `cycles`. When `displayHeld` is true the LCD has stopped updating, even if sensor cycles continue. Unavailable numbers are returned as `null`.

The confirmation window on the device is 45 seconds. A rejection returns 403. An upload may pause for up to 30 seconds. After that, or after 120 seconds in total, it returns 408. A restore can return 409 if the screen is busy, the archive contains future readings or another restore is pending. A history import requires a supervisor with recovery support. If the response is lost, check the device before retrying. [Committed imports](docs/OTA.md#backup) finish on the next Local Air start. Repeating an import keeps existing quarter-hours. A busy operation returns 503, an invalid package returns 422, and insufficient space for OTA returns 507.
