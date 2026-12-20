# Local Air for Qingping CGS1

**English** · [Русский](README.ru.md)

[Website](https://dremchee.github.io/local-air/) · [Documentation](https://dremchee.github.io/local-air/docs) · [Compare with stock](https://dremchee.github.io/local-air/compare) · [Install](https://dremchee.github.io/local-air/install)

Local Air replaces the stock software on the first-generation Qingping CGS1 air monitor with open Rust programs that work entirely in your home network. The bootloader, kernel and sensors stay as they are, and the stock app stays on the device for rollback.

## Why replace the stock firmware

- **No vendor cloud.** No Qingping or Mi Home account. With Local Air running, the monitor sent traffic only to the local MQTT broker during a 10-minute capture.
- **31 days of 15-minute history** instead of 24 hours, on the touchscreen and in a browser, with JSON export.
- **Home Assistant without integrations.** MQTT to your own broker with Discovery for all five readings and availability for each of them. The Qingping message format is available for existing setups.
- **Settings from your phone.** A web panel on your LAN for the display, sensors, Wi-Fi, time, weather and MQTT.
- **Same readings as stock.** Local Air reproduces the stock processing for every sensor. Over the same quarter-hour, its values matched SnowApp exactly.
- **Safe to try.** One trial boot before anything is permanent, signed updates over Wi-Fi with automatic rollback, and a return to the stock app if Local Air fails.

[Full comparison and device measurements](https://dremchee.github.io/local-air/compare#evidence)

## Install

[Install over USB in Chrome or Edge](https://dremchee.github.io/local-air/install#browser). You need a CGS1 on firmware 4.1.8_0287 with [USB debugging enabled](https://dremchee.github.io/local-air/install#stock-debug). The wizard checks the CO₂ sensor automatically. Support for the early Sensirion SCD30 board is experimental. The project is a preview: first installation on an untouched monitor still needs field testing.

## Documentation

- [User guide](https://dremchee.github.io/local-air/docs) · first start, sensors and history, web panel, MQTT, backups, updates.
- [Device API](API.md) · readings, history, MQTT and the HTTP settings API.
- [Hardware](HARDWARE.md) · RK3128, 256 MiB RAM and NAND, 720 × 720 display, partitions and sensor wiring.
- [Updates and backups](docs/OTA.md) · package signing, Wi-Fi updates, rollback and history retention.
- [Maintenance and recovery](INSTALL.md) · the USB command-line installer.
- [Extensions](EXTENSIONS.md) · planned screens, widgets and integrations without rebuilding the firmware.

## Development

[Development guide](docs/DEVELOPMENT.md) · building, tests, the virtual CGS1 in Docker and device paths. Run `make check` before committing.

[Roadmap](PLAN.md) · [Project history](docs/HISTORY.md) · [References](LINKS.md) · [Standalone mode internals](station/docs/APPLIANCE.md)
