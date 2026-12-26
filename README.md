# Local Air for Qingping CGS1

**English** · [Русский](README.ru.md)

[Website](https://dremchee.github.io/local-air/) · [Documentation](https://dremchee.github.io/local-air/docs) · [Compare with stock](https://dremchee.github.io/local-air/compare) · [Install](https://dremchee.github.io/local-air/install)

Local Air replaces the stock software on the first-generation Qingping CGS1 air monitor with free, open-source Rust programs that work entirely in your home network. The bootloader, kernel and sensors stay as they are, and the stock app stays on the device for rollback.

## Why replace the stock firmware

- It is written from scratch in Rust, with a new interface that renders on the GPU at 60 fps. All of Local Air takes about 33–38 MiB of memory, against about 50 MiB for the stock app alone.
- It needs no Qingping or Mi Home account. During a 10-minute traffic capture, the monitor talked only to the local MQTT broker.
- It keeps 15-minute readings for 31 days instead of 24 hours. You can see them on the touchscreen or in a browser and export them as JSON.
- Home Assistant Discovery adds five air readings from your MQTT broker. Builds with [illuminance support](station/docs/MQTT.md#plain-mqtt) also report ambient light in lux. Each sensor has its own availability. Existing setups can keep the Qingping message format.
- You change settings from a phone, in a web panel on your home network.
- It reproduces the stock processing for every sensor. Over the same quarter-hour, its values matched SnowApp exactly.
- Nothing is permanent until you confirm a trial boot. Updates over Wi-Fi are signed and roll back on failure, and if Local Air itself fails, the monitor returns to the stock app.

[Full comparison with the stock firmware](https://dremchee.github.io/local-air/compare)

## Install

[Install over USB in Chrome or Edge](https://dremchee.github.io/local-air/install#browser). You need a CGS1 on firmware 4.1.8_0287 with [USB debugging enabled](https://dremchee.github.io/local-air/install#stock-debug). The wizard checks the CO₂ sensor automatically. Support for the early Sensirion SCD30 board is experimental. The project is a preview: first installation on an untouched monitor still needs field testing.

## Documentation

- [User guide](https://dremchee.github.io/local-air/docs) · first start, sensors and history, web panel, MQTT, backups, updates.
- [Device API](API.md) · readings, history, MQTT and the HTTP settings API.
- [Hardware](HARDWARE.md) · RK3128, 256 MiB RAM and NAND, 720 × 720 display, partitions and sensor wiring.
- [Updates and backups](docs/OTA.md) · package signing, Wi-Fi updates, rollback and history retention.
- [Maintenance and recovery](INSTALL.md) · the USB command-line installer.
- [Mac simulator](https://dremchee.github.io/local-air/simulator) · demo readings, USB monitoring and add-on previews.
- [Your own screen](https://dremchee.github.io/local-air/develop) · write a screen in Rust and see it in the simulator on a Mac after every save.

## Development

[Development guide](docs/DEVELOPMENT.md) · building, tests, the virtual CGS1 in Docker and device paths. Use package-level Cargo checks and tests during development.

## License

Local Air is free software under the [GNU GPL v3 or later](LICENSE). The shared libraries in [platform](platform/), [core](core/), [services](services/), [interface](interface/) and [crates](crates/) are available under [MIT](crates/LICENSE-MIT) or [Apache 2.0](crates/LICENSE-APACHE), at your choice.

[Roadmap](PLAN.md) · [Project history](docs/HISTORY.md) · [References](LINKS.md) · [Standalone mode internals](station/docs/APPLIANCE.md)
