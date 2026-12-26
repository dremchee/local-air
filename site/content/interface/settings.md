<script setup>
import LcdClip from "../../.vitepress/theme/LcdClip.vue"
</script>

[← Touchscreen tour](../interface.md)

# Controls and settings {#quick-controls}

Swipe left from the readings to open the quick-control page. Three large targets give access to Wi-Fi, brightness and the complete settings menu.

**Compared with the stock firmware**

- The menu groups settings by purpose. The Qingping cloud items (Qingping+, Qingping IoT, Automation) are gone, because Local Air works without the cloud.
- Offsets keep fractions. The stock firmware drops the fractional part in some cases.
- The PM2.5 fan can pause at night or run every 15, 30 or 60 minutes.

<div class="screens">

<LcdClip clip="swipe" caption="Swipe between the readings and quick controls with Parallax." />

[![Turn off Auto to set brightness with the slider.](/screens/cgs1-light.png)](/screens/cgs1-light.png)
*Turn off Auto to set brightness with the slider.*

</div>

Tap the centre light control to reveal the brightness panel. You can switch between automatic and manual brightness and drag the slider. The same setting appears in the full Display section. When automatic mode is active, the slider displays the current level. Swiping away closes the brightness panel, and a touch that starts on the slider controls brightness throughout that gesture.

## Settings menu and presentation {#settings}

Local Air arranges 13 built-in tiles in two columns. When an add-on has settings or screens, **Add-ons** appears next to **About**. The order groups everyday configuration, measurement controls, connectivity and maintenance.

<div class="screens">

[![Top of the menu with everyday settings.](/screens/cgs1-menu.png)](/screens/cgs1-menu.png)
*Top of the menu with everyday settings.*

[![Scroll down for connections and maintenance.](/screens/cgs1-bottom.png)](/screens/cgs1-bottom.png)
*Scroll down for connections and maintenance.*

</div>

| Group | Screens |
| --- | --- |
| Display and navigation | Display, Navigation |
| Language and local time | Language, Date and time, Location |
| Sensor readings | Units, Standard, Sensors |
| Connectivity | Web interface access, Private cloud (MQTT) |
| Maintenance | System update, Reset settings, About |

The settings list scrolls beneath a fixed heading. Returning from a section restores the previous scrolling position. Long tile labels can wrap or shorten to fit. Switches and period selectors have a shared visual design, with a moving selection for segmented controls.

Lists slow down after a swipe and spring back at the edges. Tap to stop scrolling.

In preview mode, **Installation** appears at the bottom of the screen after initial setup. Swipe it down to reach a key underneath. It returns when you change screens or after 8 seconds without a touch.

Dialogs use consistent placement for actions. The main action is on the right, and cancellation or a secondary action is on the left. Destructive actions have a separate colour. When resetting settings, the monitor ignores taps on Reset for the first 400 ms after Continue. This prevents a double tap from confirming the reset.

If power fails after the monitor records your confirmation, Local Air completes the reset the next time it starts. Wait for initial setup to appear before reconnecting to Wi-Fi.

### Choose the home readings {#home-readings}

Open **Settings → Sensors → Home screen** and switch off any readings you want to hide. Keep at least one visible. Tap a small card on the home screen to make it the main reading. The monitor remembers your choices. Hiding a card leaves measurement, history and screensavers unchanged.

The same **Sensors** menu contains **Offsets**, **Sensor calibration** and **PM2.5 sensor**.

### Adjust a reading {#offsets}

Open **Settings → Sensors → Offsets → Temperature**. Choose **Subtract**, enter 0.5 °C and confirm with the check mark. If the sensor reads 22.2 °C, the card now shows 21.7 °C. This adjustment leaves the sensor calibration and earlier history intact.

<div class="screens">

[![Check active offsets for all five readings.](/screens/cgs1-offsets.png)](/screens/cgs1-offsets.png)
*Check active offsets for all five readings.*

[![Subtract 0.5 °C from the temperature reading.](/screens/cgs1-offset-edit.png)](/screens/cgs1-offset-edit.png)
*Subtract 0.5 °C from the temperature reading.*

</div>
