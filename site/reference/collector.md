---
title: Local collector
description: Loopback HTTP API routes for the collector, with examples, snapshot and history fields, and errors.
---

[← HTTP API](../reference.md)

# Local collector {#local-collector}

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

## Collector endpoints {#collector-endpoints}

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

## Snapshot fields {#snapshot-fields}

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

## History {#history}

Series are returned in `sensors.<key>` and the derived indices `indices.poa` and `indices.pmv`, ordered oldest to newest. Empty slots remain at their original positions.

- For `24h`, `step_ms` is 900000 and each element is a number or `null`.
- For `30d`, each element is an object with `min` and `max`, or `null`. A fixed offset query uses a step of 86400000 ms. The default daily grouping uses UTC+3.
- `start_ms` and `end_ms` mark the first and last interval starts; `now_ms` is the query time.
- Monthly queries accept one optional `day_offset_s` argument between −86399 and 86399, or a `day_starts_s` argument containing 31 comma-separated Unix-second midnight timestamps in chronological order, including the end boundary. The latter handles daylight-saving boundaries and returns `step_ms:null`.
- Display history reports `offsets_applied:true`. A pending history write can produce `history_pending:true`; retry later. Check the advertised `history_display`, `history_day_offset` and `history_day_starts` flags for compatibility.

## Collector errors {#collector-errors}

An error contains an `error` string such as `{"error":"clock_unavailable"}`.

| HTTP | Error | Meaning |
| --- | --- | --- |
| 400 | `bad_request` | Invalid request |
| 404 | `not_found` | Unknown endpoint or invalid history parameters |
| 405 | `read_only` | Method other than GET |
| 431 | `headers_too_large` | Headers exceed 4096 bytes |
| 503 | `clock_unavailable`, `history_unavailable` | The clock or stored history is unavailable |

The first byte must arrive within about 200 ms and headers within 750 ms. A stalled request may be closed.
