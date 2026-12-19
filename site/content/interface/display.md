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
| Screen saver | Analogue clock, animated flip clock, or flip clock with readings. Start after 1, 5, 10, 15 or 30 minutes, or disable it. Preview the chosen clock directly from settings. |
| Automatic screen off | Independent delays for external power and battery. |
| Night hours | Choose the start and end with scrolling time selectors. Night settings can also be shared with the PM2.5 night schedule. |

The clocks share the same local time. The analogue second hand moves smoothly between positions, and flip-clock digits animate during a change. A short press of the power button blanks or wakes the display. A long press opens the power menu, where shutting down requires a separate confirmation.

<div class="screens">

[![Choose a clock and tap Preview.](/screens/cgs1-saver.png)](/screens/cgs1-saver.png)
*Choose a clock and tap Preview.*

<LcdClip clip="flip" caption="The minute turns while the sensor readings stay visible." />

</div>

While the display is blank, the collector continues sampling. See [screen controls](../guide#adjust-the-screen) and [the PM2.5 night schedule](../sensors#night).

## Night measurements {#night}

**Settings → PM2.5 sensor** lets you pause measurements at night, run continuously or sample every 15, 30 or 60 minutes. Use the display’s night hours or set a separate interval. A longer pause can leave gaps in the 15-minute chart.

<div class="screens">

[![Night schedule from 23:00 to 07:00.](/screens/cgs1-pm25-night.png)](/screens/cgs1-pm25-night.png)
*Night schedule from 23:00 to 07:00.*

[![Continuous operation and three measurement intervals.](/screens/cgs1-pm25-interval.png)](/screens/cgs1-pm25-interval.png)
*Continuous operation and three measurement intervals.*

</div>
