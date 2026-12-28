<script setup>
import LcdClip from "../../.vitepress/theme/LcdClip.vue"
</script>

[← Touchscreen tour](../interface.md)

# Display and power {#display}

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
| Screen saver | Eyes, analogue clock, animated flip clock, or flip clock with readings. Start after 1, 5, 10, 15 or 30 minutes, or disable it. Preview the chosen screen saver directly from settings. |
| Automatic screen off | Independent delays for external power and battery. |
| Night hours | Choose the start and end with scrolling time selectors. Night settings can also be shared with the PM2.5 night schedule. |

Open **Style** to select a screen saver, then go back. **Settings** appears below **Style** for Eyes, the analogue clock and the flip clock with readings. Tap **Preview** to try your selection.

All four screen savers fade in through black. Touch the screen to return to the previous page. This first touch only dismisses the screen saver.

**Eyes** blinks and looks around. The icon beside the indoor reading follows the same color scale as the home screen. White squares on a fixed grid fade gradually, leaving a short trail as the eyes move. The eyelids droop with rising CO₂ and squint with rising PM2.5. Higher TVOC makes the eyes glance sideways. The eyes adapt to the last few seconds of ambient light, even at manual brightness. A lingering light shadow draws their gaze to the center. A deeper shadow prompts a wink and a smile with stars. The sensor cannot tell which side someone is on or how close they are. Shadows never wake a blank screen.

Open **Eyes → Settings → Grid size** to choose 48×48, 60×60 (default) or 72×72. Smaller cells give the eyes finer outlines and make the full-screen clock digits smaller. The eyes keep their size and position.

In **Eyes → Settings → Clock**, enable **Date** to show the weekday and date below the time. With sleep enabled and **Clock** set to **Always**, open **Full screen**. Choose how long to wait after the eyes fall asleep. The options are 5, 15 or 30 seconds and 1 minute. The default is 15 seconds. Select **Never** to keep the small clock above the sleeping eyes. When the eyes react to a shadow or a change in readings, they reappear.

The clocks share the same local time. The analogue second hand moves smoothly between positions, and flip-clock digits animate during a change. A short press of the power button blanks or wakes the display. A long press opens the power menu, where shutting down requires a separate confirmation.

<div class="screens">

[![Choose a screen saver and tap Preview.](/screens/cgs1-saver.png)](/screens/cgs1-saver.png)
*Choose a screen saver and tap Preview.*

[![Eyes with weather, time and indoor CO₂.](/screens/cgs1-eyes.png)](/screens/cgs1-eyes.png)
*Eyes with weather, time and indoor CO₂.*

<LcdClip clip="flip" caption="The minute turns while the sensor readings stay visible." />

</div>

While the display is blank, the collector continues sampling. See [screen controls](../guide#adjust-the-screen) and [the PM2.5 night schedule](../sensors#night).

## Night measurements {#night}

With the sensor on, **Settings → Sensors → PM2.5 sensor** lets you pause measurements at night, run continuously or sample every 15, 30 or 60 minutes. Use the display’s night hours or set a separate interval. A longer pause can leave gaps in the 15-minute chart.

<div class="screens">

[![Night schedule from 23:00 to 07:00.](/screens/cgs1-pm25-night.png)](/screens/cgs1-pm25-night.png)
*Night schedule from 23:00 to 07:00.*

[![Continuous operation and three measurement intervals.](/screens/cgs1-pm25-interval.png)](/screens/cgs1-pm25-interval.png)
*Continuous operation and three measurement intervals.*

</div>
