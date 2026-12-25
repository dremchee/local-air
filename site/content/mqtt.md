---
title: MQTT and Home Assistant
description: Connect Local Air to a local MQTT broker, discover entities in Home Assistant and troubleshoot readings.
---

# MQTT and Home Assistant

On the stock firmware, getting readings into Home Assistant needs Qingping Private Access or a third-party integration that understands the Qingping format. Local Air publishes five air readings and ambient light straight to an MQTT broker in your local network, and Home Assistant Discovery creates the entities for you. Home Assistant is optional. Sensor polling, the screen and local SQLite history continue when the broker is unavailable.

## Connect to a broker {#connect-to-a-broker}

1. Run an MQTT broker, such as Mosquitto, on a computer, NAS or Home Assistant in the same network. Create an account for the CGS1 that may publish its telemetry and discovery topics. With anonymous access allowed on the broker, leave the credentials empty.
2. On the CGS1 open **Settings → Private cloud → Local MQTT**, or **MQTT** in the [web panel](./web).
3. Enter the broker's IPv4 address, the port (usually 1883), a device suffix such as `living_room` and the account.
4. Choose the **Local** format, turn on **Home Assistant Discovery** and save with publishing on. The connection status updates within a few seconds.
5. Point the Home Assistant MQTT integration at the same broker. Open the CGS1 device to see the five air sensors. Builds with [illuminance support](./mqtt/messages#illuminance) add a sixth sensor. Version 0.2.17 publishes only the five air readings.

The broker must have a private IPv4 address. The suffix is 1–24 lowercase Latin letters, digits or underscores, different for each device on the broker; `sim_` is reserved for simulations. The client ID becomes `local_air_<suffix>`. The username takes up to 64 bytes and the password up to 128. After changing the address, port or username, enter the password again: the web panel never shows a saved one.

::: warning Local network
MQTT uses an unencrypted connection. Keep the broker within a trusted network, restrict access to its ports, and choose a separate MQTT password. The Local Air web password, MQTT account and Home Assistant login are separate credentials.
:::

**Integrations and message formats**

- [Home Assistant Discovery and manual sensors](./mqtt/home-assistant.md)
- [Local message format, topics and broker observation](./mqtt/messages.md)
- [Qingping compatibility format](./mqtt/qingping.md)

## Send readings manually {#send-readings-manually}

**Settings → Private cloud → Send readings**, or the same button in the web panel, resends the air readings with their original timestamps and takes a fresh light reading when supported. Manual sends use QoS 1. The Qingping format combines the readings in one type 12 packet.

A broker acknowledgement means the broker received the messages; check Home Assistant separately. **No fresh readings** means there was nothing valid to send. **No broker acknowledgement** means the result is unknown, and some messages may have arrived.

Local Air only publishes over MQTT. Settings change on the display or in the [web panel](./web).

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

To test without a device, see [build and simulation](./build).
