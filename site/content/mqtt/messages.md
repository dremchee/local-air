---
title: Local message format
description: MQTT topics, payloads, availability and simulated readings in the Local format.
---

[← MQTT and Home Assistant](../mqtt.md)

# Local message format {#local-message-format}

With suffix `living_room`, the real device's topic root is `local-air/device/local_air_living_room`.

| Channel key | Measurement | Unit |
| --- | --- | --- |
| `co2` | Carbon dioxide | ppm |
| `pm25` | Fine particles PM2.5 | μg/m³ |
| `temperature` | Temperature | °C |
| `humidity` | Relative humidity | % |
| `tvoc` | Total volatile organic compounds | ppb |
| `illuminance` | Illuminance | lx |

The values use the collector's base units. The user display corrections and display unit changes are applied separately to the LCD and web history. MQTT does not apply those user display corrections.

| Topic relative to root | Payload | QoS | Retained |
| --- | --- | --- | --- |
| `availability` | `online` or `offline` for the collector | 1 | Yes |
| `co2/availability` | `online` or `offline` for the channel | 1 | Yes |
| `co2/state` | JSON with a fresh numeric reading | 0 (automatic), 1 (manual report) | No |

The six channel keys share the same topic structure. An example CO₂ state message with illustrative measurements and a timestamp in Unix milliseconds follows.

```json
{
  "simulated": false,
  "sampled_ms": 1800000000000,
  "unit": "ppm",
  "value": 747.0
}
```

Consumers should consider both the device and the channel availability. During sensor warm-up, disablement, faults, stale measurements or when the clock cannot provide trusted timestamps, numeric messages are omitted. A newly subscribed client receives a state when the next valid measurement is published. The broker can retain availability while the previous numeric state has expired.

The collector checks freshness against the measurement age and the sensor-specific expiry. A clock adjustment does not extend a sample's lifetime. Zero is a valid measurement; missing measurements should remain missing.

## Ambient light in lux {#illuminance}

For a device with the suffix `living_room`, subscribe to `local-air/device/local_air_living_room/illuminance/state`. This example shows 3 lux.

```json
{"simulated":false,"sampled_ms":1800000000000,"unit":"lx","value":3.0}
```

The CGS1 reads ambient light from the BH1721 about once a second, even with the screen off. A read error makes this channel `offline`. Zero lux is valid. The simulator and the on-device history omit this channel.

Check both `availability` and `illuminance/availability` under the same device root. Firmware 0.2.17 does not publish this channel.

## Observe a broker {#observe-a-broker}

For an isolated test broker on your computer that explicitly permits anonymous subscriptions, a read-only subscriber can display the topic names and payloads.

```sh
mosquitto_sub -h 127.0.0.1 -p 18883 -v \
  -t 'local-air/device/local_air_living_room/#'
```

Replace the address, port and suffix with your actual broker parameters when appropriate. For an authenticated broker, configure credentials privately in your MQTT client. Avoid putting passwords in terminal history or published configuration examples. In Home Assistant, MQTT's **Listen to a topic** diagnostic can subscribe to the same wildcard.

To use simulated readings without connecting a physical device, start the collector from the `station/` directory with the same isolated broker already running.

```sh
cargo run --locked --offline -- --simulate --mqtt-port 18883 --mqtt-id lab --ha-discovery
```

Subscribe to the simulator's separate topic namespace in another terminal.

```sh
mosquitto_sub -h 127.0.0.1 -p 18883 -v \
  -t 'local-air/sim/local_air_sim_lab/#'
```

MQTT settings supplied to the simulator apply only to that process. Its timestamps are virtual milliseconds and its readings have `simulated:true`. Keep the test broker separate from production Home Assistant.
