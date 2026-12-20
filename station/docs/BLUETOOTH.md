# Bluetooth on the Qingping CGS1

December 16, 2026 · first-generation CGS1 · Linux 3.10.104 · base 4.1.8_0287 · standalone mode

**ADB inspection summary.** The internal Bluetooth registers respond through the Wi-Fi driver. We could not bring up full Bluetooth. The running device has no registered HCI controller and no free stock UART. The electrical connection of the HCI lines to the processor remains unconfirmed.

## What the device showed

| Check | Result |
| --- | --- |
| SDIO and Device Tree | `024C:D723`, driver `rtl8723ds`, the `wireless-wlan` node specifies `rtl8723ds`. No separate Bluetooth node was found. |
| Linux support | `hci_uart`, the `n_hci` line discipline, BlueZ, `rtk_hciattach`, and `/lib/firmware/rtlbt/rtl8723ds_*` files are present. |
| Controllers | `/sys/class/bluetooth` and the `hcitool dev` list are empty. The only `rfkill0` belongs to `wlan`. Only root hubs are visible on USB. |
| Radio status | `/proc/net/rtl8723ds/wlan0/btcoex` repeatedly returned `IsBtDisabled = 1`, `BT status = disabled`, `B_FW = 0x0`. This report cannot determine the voltage on the BT disable pin or whether traces exist. |
| Startup attempt | `hciconfig hci0 up` returned `Can't get device info: No such device`, exit code 1. The command never reached communication with the chip. After the check, Wi-Fi stayed up and the CO₂ exchange counters kept increasing. |

## RTL8723DS eFuse and registers

The device runs driver `v5.6.6_33244.20190426_COEX20181130-2e2e`. The files below come from `/proc/net/rtl8723ds/wlan0/`. Addresses and conditions were verified against the device's kernel code. Links to an earlier open-source driver version explain the purpose of the fields.

| Observation | Conclusion |
| --- | --- |
| `efuse_map` · byte `0xC3 = 0x11` in the driver copy and in the hardware Wi-Fi map | In `Hal_EfuseParseBTCoexistInfo_8723D`, bit 0 sets single antenna and bit 6 selects the S1 path. Consistent with `1 / Shared / S1` in the report. [Antenna configuration breakdown](https://github.com/lwfinger/rtl8723ds/blob/master/hal/rtl8723d/rtl8723d_hal_init.c#L3741). This byte cannot establish the UART routing. |
| `read_reg` · `0x68 = 0xB205C80C` | Bit 18 [BT_FUNC_EN](https://github.com/lwfinger/rtl8723ds/blob/master/include/hal_com_reg.h#L1770) is set. The driver uses it to enable Wi-Fi/BT coexistence handling. |
| `read_reg` · `0xA0 = 0x05000004` | Mode `0xA3 = 5` is already selected, low byte `0xA0 = 4`. This matches the BT activity check in the `btrmap` branch of our kernel. |
| `btreg_read` · `vendor 0xAC = 0x9000`, `vendor 0xAE = 0x0001` | Obtained twice, the second time in reverse order. BT read requests went through the [internal service channel in the chip](https://github.com/lwfinger/rtl8723ds/blob/master/hal/hal_btcoex.c#L1821). The driver checks the response, request number, and completion code. This does not require any exchange over the external UART. |
| `read_reg` · `0xAA = 0x0000` in three consecutive samples | In `halbtc8723d1ant_monitor_bt_enable_disable`, two consecutive reads with bit 1 cleared result in `IsBtDisabled = 1`. This is an [activity indicator for radio coexistence](https://github.com/lwfinger/rtl8723ds/blob/master/hal/btc/halbtc8723d1ant.c#L1151). It is consistent with the responses to service requests. |

The `0xEAEAEAEA` values in some direct reads of counters `0x770` and `0x774` were excluded from interpretation. The driver's BT status decision was established independently of these counters.

**eFuse check boundary.** We read the logical Wi-Fi map with the coexistence parameters. We did not read the separate BT bank via `btrmap`. In this kernel, even a read request calls `Hal_BT_EfusePowerSwitch`, which changes the power and isolation bits in `0x6B`. This branch has no matching restore call. Such an experiment would not establish where the board traces go.

## Kernel and configuration check

The SHA-256 hashes of the `rknand_kernel` and `rknand_resource` partitions matched the December 14 images. The running kernel's symbol list was used to verify the handlers in the `kernel.img` copy. The embedded `rk-kernel.dtb` tree from `resource.img` was compared against the active tree.

- `hci_uart_init` registers H4 and Realtek H5. The `n_hci` discipline is available. The `rfkill_bt` driver is registered, but no device is bound to it. The tree contains `wlan-platdata`, with no `bluetooth-platdata` node.
- `rtk_hciattach` has an RTL8723DS profile. In both `rtl8723d_config` and `rtl8723ds_config`, UART parameter `0x0C` contains code `0x04928002`. In the utility's table, this corresponds to 1,500,000 baud. Per the [Realtek format](https://github.com/torvalds/linux/blob/master/drivers/bluetooth/btrtl.c#L1444), the first file enables hardware flow control and the second disables it. These are initialization settings and do not show the current baud rate or port assignment.
- SDIO exposes a single Wi-Fi function. No HCI-over-SDIO transport was found in this build. Radio functionality, BLE scanning, and peripheral connections remain untested.

After the measurements, the read selectors were restored to their initial state (`read_reg` with no address selected, `btreg_read` on `rf 0`). No eFuse writes were made, and the `write_reg` and `btreg_write` commands were not used. Wi-Fi stayed up and the CO₂ exchange counters kept increasing.

## Where the UARTs are connected

| Port | What is confirmed |
| --- | --- |
| UART0 · `ttyS0` | [Senseair S8 CO₂ sensor](RECORDING.md). The descriptor is held open by `air-service`. |
| UART1 · `ttyS1` | In the Device Tree, `fiq-debugger` specifies `status=okay` and `rockchip,serial-id=1`. The `ttyFIQ0` console is active, and the shell process has its descriptors open. Zero counters on `ttyS1` do not mean the UART is free. The CTS pin coincides with GPIO40, which is used by the touchscreen interrupt. |
| UART2 · `ttyS2` | [PM2.5 sensor](../src/live/particles.rs). GPIO50 and GPIO51 are assigned to its lines. Even with the sensor disconnected, this is its stock port. |

Strings in the stock `/usr/bin/rkrtkbt` reference `rfkill0` and `ttyS0`. These assignments conflict with Wi-Fi and CO₂. We did not run the utility, reconfigure the UARTs, or change GPIO or autostart settings.

## How to determine the physical routing

The [CGS1 teardown](https://wiki.liutyi.info/display/CO2/Qingping%2BCGS1%2Binside) shows board `Snow_PB_MB_P12_20210331`. RTL8723DS is legible in the macro photo. The marking on our board still needs to be checked. The black solder mask and hidden layers make it impossible to tell from the photo where the lines go.

According to the [RTL8723DS-CG documentation](https://datasheet.lcsc.com/datasheet/pdf/c494e1c39d5f0a62747ce0c16bf5d494.pdf?productCode=C2762334#page=13), Wi-Fi uses SDIO, and a separate HS-UART is provided for Bluetooth HCI. See Figure 3, Table 4, and the description of `BT_DIS#`.

A definitive answer requires the schematic for this specific board or a continuity check on an unpowered board with the battery disconnected. Trace pins 25 (`UART_IN`), 27 (`UART_OUT`), 26 (`UART_CTS`), and net 43 (`BT_DIS#`, a low level disables Bluetooth and UART). It is important to distinguish routing to test pads from a connection to the processor. If a separate path turns up, the next check is an HCI controller response while keeping the sensors, touch input, and Wi-Fi working.
