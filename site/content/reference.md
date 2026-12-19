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

- [Local collector](./reference/collector.md) — loopback API, snapshots, history and collector errors.
- [Web API authentication and reads](./reference/web-api.md) — sessions, read-only routes and browser examples.
- [Maintenance and web commands](./reference/maintenance.md) — updates, backups, configuration commands and web API errors.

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
