# Qingping Air Monitor CGS1

The tested CGS1 has **256 MiB of RAM and 256 MiB of NAND**. Linux sees about 220 MiB of RAM. A 112 MiB `/data` partition holds programs, settings, and history. In the build with the stock dashboard and the standalone app, it had **21.1 MiB** left for new files on December 16, 2026.

This page describes a first-generation CGS1 with firmware `4.1.8_0287` and a Senseair S8 CO₂ sensor. The data was read over USB from a working unit. If your board revision or sensor configuration differs, check compatibility first using the [installation guide](INSTALL.md).

## Key specifications

| Component | What is installed |
| --- | --- |
| Processor | Rockchip RK3128, 4 Arm Cortex-A7 cores, 32-bit ARMv7 architecture. The driver allows frequencies from 216 to 1320 MHz, `interactive` governor |
| Graphics | Mali-400 MP2 in the RK3128. The touchscreen interface requires Mali-400 and OpenGL ES 2.0. The LCD uses DRM on `/dev/dri/card0` |
| Display | 3.1″ touch LCD, 720 × 720 pixels. The active output in Linux is `card0-LVDS-1`. An XRGB8888 frame takes 2,073,600 bytes, about 1.98 MiB without row alignment |
| Input and backlight | `event0` is the FTS touchscreen, `event1` is the RK816 power button, `event2` is rk29-keypad. Backlight driver `rk28_bl`, maximum 1000 in driver units |
| Wi-Fi | 2.4 GHz, 802.11 b/g/n. Device `024C:D723` on the SDIO bus, driver `rtl8723ds` |
| Bluetooth | On this unit, Linux did not register an HCI controller. Bluetooth and BLE functionality is not confirmed |
| Power and clock | USB-C, built-in lithium-ion battery, RK816 power controller with hardware clock `rtc0` |
| System | Linux 3.10.104, `armv7l`. Rust targets are `armv7-unknown-linux-musleabihf` for `air-service` and `armv7-unknown-linux-gnueabihf` for `air-display`. Service access over USB via ADB |

The processor details are listed in the [Rockchip description](https://www.rock-chips.com/a/en/News/Press_Releases/2016/1128/804.html) and the [RK3128 device tree in Linux](https://github.com/torvalds/linux/blob/master/arch/arm/boot/dts/rockchip/rk3128.dtsi). Case, display, and connectivity specs depend on the model. For the CGS1, battery figures disagree. The [early manual](https://fccid.io/m/dcad6e2a2e36370a03a520d693f05b1d396fb2c377c8cc1268e431a68f500d4b.pdf#page=4) lists 2000 mAh, and [another edition of the CGS1 manual](https://manuals.plus/m/aecc1e0201180fc21595082d3dadb3588f89f0fd5b89c2712a3c8d9d233b3430_optim.pdf#page=2) lists 1800 mAh. The RK816 driver settings on our board are `design_capacity = 1941`, `design_qmax = 2000`. Actual remaining capacity was not measured.

## RAM

| Metric | Value | How to read it |
| --- | ---: | --- |
| Physical RAM | 256 MiB | In `/proc/iomem`, the System RAM range runs from `0x60000000` to `0x6fffffff` inclusive. In the device tree, the size is `0x10000000` bytes |
| Memory available to Linux | 220.1 MiB | `MemTotal` is 225,416 KiB. The rest of physical memory is taken by the kernel and system reserves |
| `/tmp` limit | 110.1 MiB | The tmpfs file system consumes shared RAM as data is written. Its limit does not add to `MemTotal` |
| Swap | 0 | `SwapTotal` is zero |

Free memory changes during rendering, web interface activity, and file uploads. `MemFree` shows free pages at the moment of reading. The kernel can reclaim part of the memory used by the file cache. The event log and trial panel files in tmpfs disappear after a reboot.

## Persistent storage

The Rockchip driver reports capacity `256 MB`, ID `1590da98`, and FTL version `5.0.40` in `/proc/rknand`. The FTL maps logical addresses to physical NAND pages. This data cannot establish the exact chip part number or guaranteed write endurance.

| Partitions from `/proc/partitions` | Size, MiB | Purpose |
| --- | ---: | --- |
| `rknand_uboot`, `rknand_misc` | 4 + 4 | Bootloader and service data |
| `rknand_recovery`, `rknand_baseparamer` | 10 + 1 | Recovery environment and board parameters |
| `rknand_resource`, `rknand_kernel`, `rknand_boot` | 24 + 16 + 56 | Resources, kernel, and boot system |
| `rknand_data` | 112 | Programs, settings, history, and update files |
| **Total in partitions** | **227** | The remaining chip space is not exposed by these partitions |

The root file system is mounted as read-only SquashFS. `/data` uses ext4 on top of `/dev/rknand_data`. After formatting, `df -k /data` shows a total capacity of 108,674 KiB. The `Available` column matters for installation. On the tested device, after moving old builds to a computer, it was 21,632 KiB. This is a snapshot of one specific device.

## Sensors and connections

| What is measured | Sensor or driver | Board interface |
| --- | --- | --- |
| CO₂ | Senseair S8, in profile `co2_type=2` | UART0, `/dev/ttyS0`, 9600 baud |
| PM2.5 | Particle sensor with separate power control. Exact model not determined | UART2, `/dev/ttyS2`, 9600 baud |
| Temperature and humidity | SHT3x, driver `sht3x_sensor` | I²C 3, address `0x44` |
| TVOC | Driver `voc_sgpc10` | I²C 3, address `0x58` |
| Ambient light | Driver `ls_bh1721`, used for auto-brightness | I²C 3, address `0x23` |
| Touch | FTS controller | I²C 2, address `0x38` |
| Power and clock | RK816 | I²C 0, address `0x1a` |

The system also has a `co2_scd30` entry at address `3-0061`. The entry in the I²C list alone does not confirm a second CO₂ sensor. For this configuration, S8 responses over UART are confirmed.

### Early CGS1 with Sensirion SCD30

Two sensor board variants are known. The collector [detects the variant](station/src/live/hardware.rs) once at startup and uses the result for the sensor adapters and the calibration status.

| | Senseair S8 | Sensirion SCD30, early boards |
| --- | --- | --- |
| Factory selector in `setting.ini` | One line, `co2_type=2` | One line, `co2_type=1` |
| Required driver state | No `scd30_co2` attribute under `3-0061` | Driver name `co2_scd30` and all five measurement attributes under `3-0061` |
| CO₂ access | `/dev/ttyS0`, Modbus | Factory I²C driver attributes |
| Power node for CO₂ | `pwm-co2.29/enable` | None, the driver is assumed to have power |
| Fresh-air calibration | 400 ppm, always available | 405 ppm, only with both `scd30_set_recalibration` and `scd30_read_recalibration` |
| Automatic calibration (ABC) | Can be switched on and off | Not controlled by Local Air |
| PM2.5 power | PM2.5 power and reset lines | The same lines plus `pwm-sensor.27/enable`, after checking the factory device tree |
| Temperature, humidity and TVOC | SHT3x and SGPC10 | SHT3x and SGPC10 |

An unknown, missing or repeated selector, or a selector that disagrees with the driver, stops startup. The installer and the boot guard apply the same rule. Never edit the selector to force a match.

The [SCD30 adapter](station/src/live/co2.rs) follows the factory application on 4.1.8_0287. Driver access, startup and decoding have been exercised with simulated files only. Cold-start power, live readings and rollback still need verification on a physical early board.

The [PM2.5 worker](station/src/live/particles.rs) uses the factory PWM and reset layout. Both profiles require the expected UART2 pins, disabled SDMMC0 and a verified I/O helper. With SCD30, the worker also checks that `pwm-sensor/sensor_power_gpio` matches the factory device tree before using the extra enable line. Other layouts leave PM2.5 unavailable. Physical testing should check fan start and stop, fresh PM2.5 frames and uninterrupted CO₂, climate and TVOC readings across a night pause.

## What gets installed over USB

The bootloader, kernel, and partition table stay in place. In a typical installation, the `air-service` and `air-display` programs live in `/data/.local-air/appliance/`. Measurements are stored separately in `/data/.local-air/history.sqlite3`, and settings in the app's persistent directory. The original SnowApp database remains in `/data/etc/Snow.db`.

The installer receives the bundle into RAM, verifies the files, and copies them to the persistent partition. A new installation requires the bundle size plus 12.25 MiB of headroom on `/data`. A trial run and a [rollback from a computer](INSTALL.md#usb-rollback) change the app startup script. If a custom dashboard was running before installation, the rollback restores it.

## How to check your unit

These commands only read data. Connect one device over USB with ADB available.

```sh
adb -d shell 'uname -srm; grep "^Hardware" /proc/cpuinfo; cat /sys/devices/system/cpu/present'
adb -d shell 'grep "System RAM" /proc/iomem; grep -E "^(MemTotal|MemFree|Cached|SwapTotal):" /proc/meminfo'
adb -d shell 'head -4 /proc/rknand; cat /proc/partitions; df -k /data /tmp'
adb -d shell 'cat /sys/class/drm/card0-*/modes; cat /sys/class/rtc/rtc0/name'
```

To track NAND wear, compare the `min_EC`, `avg_EC`, and `max_EC` values from `/proc/rknand` on different days. A single reading is not enough to predict storage lifespan.
