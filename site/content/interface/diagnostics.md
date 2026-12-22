[← Touchscreen tour](../interface.md)

# Network and diagnostics {#local-settings}

On the touchscreen, you can scan and connect to Wi-Fi networks, configure your own [MQTT broker](../mqtt) through the Private cloud section and check publication status. Local Air adds MQTT modes for the original Qingping message format and native Home Assistant Discovery. The web access tile controls whether LAN access is enabled and shows the address when available.

**Compared with the stock firmware**

- A diagnostics page for each sensor: status, raw and processed value, sample age, polls and errors, plus a touchscreen test.
- The [debug log](../web#debug-log) is off until you turn it on. The stock firmware writes about 2 MB of logs to flash every day.
- Every saved Wi-Fi network stays available. The stock firmware leaves only the selected one enabled.
- MQTT goes to your own broker, in the Qingping format or as Home Assistant Discovery. The stock firmware publishes to a local broker only through Private Access.
- Restoring the stock firmware is a button in Diagnostics.

**About** displays the device name, model, Local Air version, CO₂ sensor, system, processor, display resolution and manufacturer. Tap **Diagnostics** at the bottom to inspect the sensor status, raw and processed values, sample age, poll and error counters, and the touch-test screen. Swipe up for the [debug log](../web#debug-log) and [Restore original firmware](../install#usb-rollback). Open **System update** to [check for updates over Wi-Fi](../ota#on-device).

<div class="screens">

[![Open a sensor or start the touchscreen test.](/screens/cgs1-diagnostics.png)](/screens/cgs1-diagnostics.png)
*Open a sensor or start the touchscreen test.*

[![CO₂ reading before and after processing, sample age and errors.](/screens/cgs1-diagnostics-co2.png)](/screens/cgs1-diagnostics-co2.png)
*CO₂ reading before and after processing, sample age and errors.*

</div>

For a broader comparison, see [Local Air and the stock firmware](../compare).
