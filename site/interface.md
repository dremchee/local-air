---
title: On-device interface
description: How Local Air changes the CGS1 touchscreen, navigation, charts, settings, weather and controls.
---

<script setup>
import LcdClip from "./.vitepress/theme/LcdClip.vue"
</script>

# The CGS1 touchscreen

Local Air includes its own interface for the original 720 × 720 touchscreen. It preserves familiar sensor cards, quick controls, clock, charts and settings from the CGS1 first revision while changing how you navigate between them and configure the device. The comparison refers to stock version `4.1.8_0287`.

These English screens use sample readings. Select an image to enlarge it. Each animation has a stop button, a GIF download and an MP4 link.

## Home and sensor cards {#home}

<div class="screens">

<LcdClip clip="cards" caption="Switch from CO₂ to temperature and back." />

[![Tap the large number for the CO₂ scale.](/screens/cgs1-co2-legend.png)](/screens/cgs1-co2-legend.png)
*Tap the large number for the CO₂ scale.*

</div>

Tap **Temperature** on the small card to move it to the top. All five readings stay visible. As the old numbers fade out, the new ones rise into place and the colour bars change with them. The transition takes 240 ms. The monitor remembers the selected card after a restart.

- CO₂, PM2.5, tVOC, temperature and humidity each have their own reading, units and status.
- Tap the large value or unit for a description of the reading and its scale. Tap the chart symbol to see measurements over time.
- During warm-up, the affected card can show a countdown or an animated preparation indicator. Disabled, failed and stale channels display a missing value. The other cards remain usable.
- The header shows the clock, Wi-Fi and battery status. You can enable the exact battery percentage in the display settings.

See [Sensors and history](./sensors) for scales, units and corrections.

## Navigation and gestures {#navigation}

Indoor readings sit between two pages. Swipe left for quick controls, or swipe right for the clock and weather when the time is set. The dots at the top track your position.

The page follows your finger. A short flick changes pages. On a slow drag, cross the centre before releasing to complete the turn. A tap stops a scrolling menu, list or chart.

Open **Settings → Navigation** to personalise the transition.

<div class="screens">

[![Navigation settings and the wrap-around switch.](/screens/cgs1-navigation.png)](/screens/cgs1-navigation.png)
*Navigation settings and the wrap-around switch.*

<LcdClip clip="effects" caption="Select an effect to see Display open and close." />

</div>

| Effect | What you see |
| --- | --- |
| Slide | The old and new pages move horizontally together. |
| Cover | One screen slides over the other while the underlying page dims and shrinks slightly. |
| Parallax | The underlying page moves at a reduced rate while the upper page slides over it. |

**Wrap around** is a separate switch. Turn it on to swipe directly from the last home page to the first. It works with all three effects.

Nested pages enter from the right and reverse on return. A rightward swipe acts like the back arrow on most settings screens. Chart, slider and keyboard gestures have their own handling. Keyboards enter from below and leave downwards. Contextual navigation returns to the screen that opened a settings section, for example a forecast without a selected city.

## History charts {#history}

Stock CGS1 firmware already offers both periods. In Local Air you can explore each one independently. Tap the chart icon on the large card. The first time you open each tab, the monitor selects the latest available reading.

<div class="screens">

<LcdClip clip="history" caption="Switch tabs to see the same sensor at two time scales." />

[![Daily CO₂ range from 608 to 1,144 ppm.](/screens/cgs1-co2-30d.png)](/screens/cgs1-co2-30d.png)
*Daily CO₂ range from 608 to 1,144 ppm.*

</div>

- **24 hours** contains 96 slots spaced 15 minutes apart. Swipe horizontally to scroll and tap a bar to see the time and value. The header and tabs stay in place. Touch the moving chart to stop it.
- **30 days** shows the highest and lowest readings for each local day. The upper dot marks the maximum, the lower dot the minimum. The figures above the plot follow that order from left to right. Today’s range grows as readings arrive.
- **Switching periods** moves the tab highlight and restores the cursor and scroll position for that period. Both positions survive a visit to the information screen. The monitor loads the history in the background and can reuse a period it has already loaded.

### Select a reading or a gap {#selection}

<div class="screens">

[![No sample at 00:15. A grey dot marks the gap.](/screens/cgs1-gap.png)](/screens/cgs1-gap.png)
*No sample at 00:15. A grey dot marks the gap.*

[![Tap the bar at 01:15 to read 884 ppm.](/screens/cgs1-picked.png)](/screens/cgs1-picked.png)
*Tap the bar at 01:15 to read 884 ppm.*

</div>

You can select an empty slot to see when a reading was missed. Its value appears as `--`. A completely empty period displays a message. Even during warm-up you can review previous readings.

Leave the cursor on the rightmost interval to follow new data. Select an older point and it stays selected while it remains within the time window. Updates wait until your gesture and scrolling finish. The [local archive](./compare#archive) keeps 15-minute samples for up to 31 days.

## About this reading {#details}

Tap the large number or its unit on the home page, or the **i** button on a chart. The information screen explains the **current** reading. It shows the unit, rating, coloured scale, threshold labels and a pointer. The same thresholds determine the colours on cards and charts before rounding.

<div class="screens">

<LcdClip clip="explain" caption="Open the explanation and return to the selected 01:15 sample." />

[![The tVOC scale shows where 128 ppb falls.](/screens/cgs1-tvoc-legend.png)](/screens/cgs1-tvoc-legend.png)
*The tVOC scale shows where 128 ppb falls.*

</div>

**CO₂.** In the clip, the selected sample is 884 ppm. The information screen shows the live reading of 761 ppm. Back returns to 884 ppm at 01:15. On this scale 1,000 ppm is still green and 1,001 ppm is yellow.

**tVOC.** The reading, unit and scale use the same display setting. Change between ppb, ppm and mg/m³ in **Settings → Units**. The text below the scale explains what the sensor measures.

### Compare the two PM2.5 scales {#pm25}

Tap the standard at the bottom of the information screen. Switch between US and Chinese thresholds, then return to the chart. The selection and measurement remain the same, while the rating may change.

<div class="screens">

[![US scale · 7 µg/m³ is rated Good.](/screens/cgs1-pm25-legend.png)](/screens/cgs1-pm25-legend.png)
*US scale · 7 µg/m³ is rated Good.*

[![Chinese scale · The same 7 µg/m³ is rated Excellent.](/screens/cgs1-pm25-alt-standard.png)](/screens/cgs1-pm25-alt-standard.png)
*Chinese scale · The same 7 µg/m³ is rated Excellent.*

</div>

### Temperature, humidity and comfort {#comfort}

Temperature and humidity open the same diagram. The horizontal axis shows temperature and the vertical axis relative humidity. The dot places both readings in relation to the shaded comfort zone. Below the plot you can compare the winter and summer ranges.

<div class="screens">

[![The dot combines 23.8 °C and 46.5% relative humidity.](/screens/cgs1-temperature-legend.png)](/screens/cgs1-temperature-legend.png)
*The dot combines 23.8 °C and 46.5% relative humidity.*

[![PMV · The marker sits in the neutral band.](/screens/cgs1-pmv.png)](/screens/cgs1-pmv.png)
*PMV · The marker sits in the neutral band.*

</div>

**PMV** estimates thermal comfort from a paired temperature and humidity sample. Tap PMV on the enlarged temperature or humidity card to open its history.

**POA** estimates how occupants may perceive air quality from CO₂. The score decreases as CO₂ rises. Tap POA on the CO₂ card. Both calculated indices have their own charts and **i** screens when available.

<div class="screens">

[![The POA shortcut is below the chart button.](/screens/cgs1-indoor.png)](/screens/cgs1-indoor.png)
*The POA shortcut is below the chart button.*

[![POA · A score of 85 on the calculated scale.](/screens/cgs1-poa.png)](/screens/cgs1-poa.png)
*POA · A score of 85 on the calculated scale.*

</div>

## Quick controls {#quick-controls}

Swipe left from the readings to open the quick-control page. Three large targets give access to Wi-Fi, brightness and the complete settings menu.

<div class="screens">

<LcdClip clip="swipe" caption="Swipe between the readings and quick controls with Parallax." />

[![Turn off Auto to set brightness with the slider.](/screens/cgs1-light.png)](/screens/cgs1-light.png)
*Turn off Auto to set brightness with the slider.*

</div>

Tap the centre light control to reveal the brightness panel. You can switch between automatic and manual brightness and drag the slider. The same setting appears in the full Display section. When automatic mode is active, the slider displays the current level. Swiping away closes the brightness panel, and a touch that starts on the slider controls brightness throughout that gesture.

## Settings menu and presentation {#settings}

Local Air reorganises the menu into 15 touchscreen tiles arranged in two columns. The order groups everyday configuration, measurement controls, connectivity and maintenance.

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
| Sensor readings | Units, Standard, PM2.5 sensor, Offsets, Sensor calibration |
| Connectivity | Web interface access, Private cloud (MQTT) |
| Maintenance | System update, Reset settings, About |

The settings list scrolls beneath a fixed heading. Returning from a section restores the previous scrolling position. Long tile labels can wrap or shorten to fit. Switches and period selectors have a shared visual design, with a moving selection for segmented controls.

Dialogs use consistent placement for actions. The main action is on the right, and cancellation or a secondary action is on the left. Destructive actions have a separate colour. When resetting settings, the monitor ignores taps on Reset for the first 400 ms after Continue. This prevents a double tap from confirming the reset.

### Adjust a reading {#offsets}

Open **Settings → Offsets → Temperature**. Choose **Subtract**, enter 0.5 °C and confirm with the check mark. If the sensor reads 23.8 °C, the card now shows 23.3 °C. This adjustment leaves the sensor calibration and earlier history intact.

<div class="screens">

[![Check active offsets for all five readings.](/screens/cgs1-offsets.png)](/screens/cgs1-offsets.png)
*Check active offsets for all five readings.*

[![Subtract 0.5 °C from the temperature reading.](/screens/cgs1-offset-edit.png)](/screens/cgs1-offset-edit.png)
*Subtract 0.5 °C from the temperature reading.*

</div>

## Clock, weather and forecasts {#weather}

Swipe right from readings to open the clock and outdoor summary. The page can show the current outdoor temperature, the daily range, weather conditions, UV and outdoor AQI when the selected provider supplies them.

Local Air adds a choice of weather provider under **Location**. You can choose a city through the touchscreen, use a supported external service or disable outdoor weather. The chosen weather source is checked before applying changes. Different sources provide different forecast periods and metrics.

Touch the weather or outdoor AQI area to open its chart. Where forecast data is available, you can switch between the next 24 hours and up to 15 local days, scroll the forecast and return to the previously selected period after the AQI explanation. A current-conditions-only provider can still fill the summary, even without chart data.

<div class="screens">

[![Daily forecast with high and low temperatures.](/screens/cgs1-weather-days.png)](/screens/cgs1-weather-days.png)
*Daily forecast with high and low temperatures.*

[![Hourly outdoor air quality forecast.](/screens/cgs1-aqi-hours.png)](/screens/cgs1-aqi-hours.png)
*Hourly outdoor air quality forecast.*

</div>

The [selected weather service](./guide#weather) supplies outdoor conditions. The indoor sensor cards continue to use the CGS1’s own sensors.

## Display, screen saver and power {#display}

The display section brings brightness, battery percentage, screen saver and display timeouts together.

<div class="screens">

[![Analogue clock with sensor dials.](/screens/cgs1-analog.png)](/screens/cgs1-analog.png)
*Analogue clock with sensor dials.*

[![Clock format, automatic time and time zone.](/screens/cgs1-datetime.png)](/screens/cgs1-datetime.png)
*Clock format, automatic time and time zone.*

</div>

<div class="screens">

[![Display controls and battery percentage.](/screens/cgs1-display.png)](/screens/cgs1-display.png)
*Display controls and battery percentage.*

[![Separate screen timeouts on external power and battery.](/screens/cgs1-auto-off.png)](/screens/cgs1-auto-off.png)
*Separate screen timeouts on external power and battery.*

</div>

| Control | Options |
| --- | --- |
| Brightness | Automatic or a manually selected level. |
| Screen saver | Analogue clock, animated flip clock, or flip clock with readings. Start after 1, 5, 10, 15 or 30 minutes, or disable it. Preview the chosen clock directly from settings. |
| Automatic screen off | Independent delays for external power and battery. |
| Night hours | Choose the start and end with scrolling time selectors. Night settings can also be shared with the PM2.5 night schedule. |

The clocks share the same local time. The analogue second hand moves smoothly between positions, and flip-clock digits animate during a change. A short press of the power button blanks or wakes the display. A long press opens the power menu, where shutting down requires a separate confirmation.

<div class="screens">

[![Choose a clock and tap Preview.](/screens/cgs1-saver.png)](/screens/cgs1-saver.png)
*Choose a clock and tap Preview.*

<LcdClip clip="flip" caption="The minute turns while the sensor readings stay visible." />

</div>

While the display is blank, the collector continues sampling. See [screen controls](./guide#adjust-the-screen) and [the PM2.5 night schedule](./sensors#night).

### Night measurements {#night}

**Settings → PM2.5 sensor** lets you pause measurements at night, run continuously or sample every 15, 30 or 60 minutes. Use the display’s night hours or set a separate interval. A longer pause can leave gaps in the 15-minute chart.

<div class="screens">

[![Night schedule from 23:00 to 07:00.](/screens/cgs1-pm25-night.png)](/screens/cgs1-pm25-night.png)
*Night schedule from 23:00 to 07:00.*

[![Continuous operation and three measurement intervals.](/screens/cgs1-pm25-interval.png)](/screens/cgs1-pm25-interval.png)
*Continuous operation and three measurement intervals.*

</div>

## Setup, language and input {#setup}

On a fresh installation, the setup wizard offers a choice of language followed by Wi-Fi setup. Wi-Fi can be skipped, so you can begin indoor monitoring offline. The wizard preserves its selected language if interrupted before completion.

<div class="screens">

[![English selected from nine display languages.](/screens/cgs1-languages.png)](/screens/cgs1-languages.png)
*English selected from nine display languages.*

[![Keyboard for entering a Wi-Fi network name.](/screens/cgs1-keyboard.png)](/screens/cgs1-keyboard.png)
*Keyboard for entering a Wi-Fi network name.*

</div>

### Switching keyboard layouts {#keyboard}

With the display set to Russian, you can type a Wi-Fi name like **Дом 5G** in two layouts. Type **Дом**, tap **RU** to the left of the space bar, then add a space and **5G**. Tap **EN** to switch back to Cyrillic. The text stays in the field and the menus stay in Russian.

<div class="screens">

[![Cyrillic keyboard with the RU key to the left of the space bar.](/screens/cgs1-keyboard-ru.png)](/screens/cgs1-keyboard-ru.png)
*Tap RU to switch to English.*

[![English keyboard with the EN key and the same Russian network name prompt.](/screens/cgs1-keyboard-ru-en.png)](/screens/cgs1-keyboard-ru-en.png)
*Tap EN to return to Russian.*

</div>

The language key is available when entering a Wi-Fi network name, searching for a city or typing an MQTT username or password. It switches between English and the current display language (Russian, German, French, Spanish, Italian or Portuguese). With English or either Chinese display language, the keyboard uses English only. Wi-Fi passwords always use the English layout.

The keyboard handles typing separately from the back gesture and highlights the key under your finger. Slide off the key before lifting your finger to cancel a tap. Sensor corrections use a numeric keypad. Date, time, units and the PM2.5 standard have dedicated settings pages.

If the clock must be recovered after a power loss, the touchscreen presents the date and time for review before applying them. Display settings and the selected main card persist across restarts.

## Local network and diagnostics {#local-settings}

On the touchscreen, you can scan and connect to Wi-Fi networks, configure your own [MQTT broker](./mqtt) through the Private cloud section and check publication status. Local Air adds MQTT modes for the original Qingping message format and native Home Assistant Discovery. The web access tile controls whether LAN access is enabled and shows the address when available.

**About** displays the hardware model, software version and local operation information. Tap the model seven times to enter diagnostics and inspect the sensor status, raw and processed values, sample age, poll and error counters, and the touch-test screen. The **System update** section also offers file-integrity verification.

<div class="screens">

[![Open a sensor or start the touchscreen test.](/screens/cgs1-diagnostics.png)](/screens/cgs1-diagnostics.png)
*Open a sensor or start the touchscreen test.*

[![CO₂ reading before and after processing, sample age and errors.](/screens/cgs1-diagnostics-co2.png)](/screens/cgs1-diagnostics-co2.png)
*CO₂ reading before and after processing, sample age and errors.*

</div>

For a broader comparison, see [Local Air and the stock firmware](./compare).
