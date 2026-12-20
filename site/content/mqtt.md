---
title: MQTT and Home Assistant
description: Connect Local Air to a local MQTT broker, discover entities in Home Assistant and troubleshoot readings.
---

# MQTT and Home Assistant

On the stock firmware, getting readings into Home Assistant needs Qingping Private Access or a third-party integration that understands the Qingping format. Local Air publishes the five indoor readings straight to an MQTT broker in your local network, and Home Assistant Discovery creates the entities for you. Home Assistant is optional. Sensor polling, the screen and local SQLite history continue when the broker is unavailable.

## Connect to a broker {#connect-to-a-broker}

1. Set up an MQTT broker such as Mosquitto on a computer, NAS or Home Assistant installation in the same network.
2. Create a dedicated MQTT account with permission to publish the device's telemetry and discovery topics. If you explicitly allow anonymous access on the broker, leave both credential fields empty.
3. On CGS1 open **Settings → Private cloud → Local MQTT**, or open the **MQTT** section in the [web interface](./web).
4. Enter the broker's private IPv4 address and port (commonly 1883). Choose a unique device suffix, for example `living_room`, and enter the broker account credentials.
5. Select the **Local** format and enable **Home Assistant Discovery** if automatic entities are wanted. Save the profile with publication enabled.
6. Check the connection status after saving. It may take several seconds for the station to apply the profile and establish the connection.
7. In Home Assistant configure the MQTT integration to use the same broker. The discovered device and its entities appear under the MQTT integration.

The broker address must be a private IPv4 address or loopback. A physical device suffix contains 1–24 lowercase Latin letters, digits or underscores. The `sim_` prefix is reserved for simulations. The generated MQTT Client ID is `local_air_<suffix>`. Use a different suffix for every device connected to the same broker.

The MQTT username and password are a pair. They support up to 64 and 128 bytes respectively. When changing the broker address, port or username, re-enter the broker password. Saved passwords are never returned by the web API.

::: warning Local network
MQTT uses an unencrypted connection. Keep the broker within a trusted network, restrict access to its ports, and choose a separate MQTT password. The Local Air web password, MQTT account and Home Assistant login are separate credentials.
:::

**Integrations and message formats**

- [Home Assistant Discovery and manual sensors](./mqtt/home-assistant.md)
- [Local message format, topics and broker observation](./mqtt/messages.md)
- [Qingping compatibility format](./mqtt/qingping.md)

## Send readings manually {#send-readings-manually}

On a connected Local profile, open **Settings → Private cloud → Send readings** or use the matching action in the browser MQTT section. The station sends the current valid readings again at QoS 1. The original sample timestamps are preserved. In Qingping mode it repeats the current type 12 packet.

Local Air only publishes over MQTT. Change settings on the display or in the [web panel](./web).

A broker acknowledgement confirms receipt of the MQTT publications by the broker. Check the display within Home Assistant separately to confirm that it consumed the messages. **No fresh readings** indicates that there were no suitable measurements to publish. **No broker acknowledgement** means the delivery result is uncertain; some messages may have arrived.

## Connection diagnostics {#connection-diagnostics}

Open the browser's MQTT status and compare the profile revision with the active revision. After the profile is written, establishing and acknowledging the broker connection is a separate operation. See the [HTTP API reference](./reference/web-api#read-only-web-endpoints) for the status response.

| Symptom or diagnostic code | What to check |
| --- | --- |
| `tcp_refused`, `connect_timeout` | Broker IP and port, firewall, network routing and the broker service |
| `auth_rejected`, `broker_rejected` | Username, password, broker authorization and topic access |
| `suback_timeout`, `puback_timeout` | Broker health, network stability and acknowledgement handling |
| `connection_lost`, `protocol_error`, `request_failed` | Broker logs and whether the device is still connected to Wi-Fi |
| Broker connected but one entity is unavailable | Sensor enabled state, warm-up, measurement age and trusted clock |
| MQTT connected but no entities in Home Assistant | Same broker in HA, Local format, Discovery enabled and topic permissions |
| State and active profile revisions differ | Allow the profile to apply, then check the reported profile error |

A broker outage triggers automatic reconnect attempts with delays of 1, 2, 4 and then 8 seconds. After reconnect, the station sends the current state. Historical SQLite data stays on the CGS1 and is available in its [web interface](./web).

For tests without hardware, see [build and simulation](./build). Implementation details live in `station/docs/MQTT.md`, `station/src/mqtt/`, `crates/mqtt-profile/src/lib.rs` and `API.md`.
