<script setup>
import LcdClip from "../../.vitepress/theme/LcdClip.vue"
</script>

[← Touchscreen tour](../interface.md)

# History charts {#history}

Stock CGS1 firmware already offers both periods. In Local Air you can explore each one independently. Tap the chart icon on the large card. The first time you open each tab, the monitor selects the latest available reading.

**Compared with the stock firmware**

- Each tab keeps its own zoom level, scroll position and selected bar, also after a visit to the help screen.
- Each 15-minute point holds readings taken at the same moment. The stock app mixed values of different ages.

<div class="screens">

<LcdClip clip="history" caption="Switch tabs to see the same sensor at two time scales." />

[![CO₂ readings grouped by the 1,000 ppm threshold on the selected day.](/screens/cgs1-co2-30d.png)](/screens/cgs1-co2-30d.png)
*CO₂ readings grouped by the 1,000 ppm threshold on the selected day.*

</div>

- **24 hours** contains 96 slots spaced 15 minutes apart. Swipe horizontally to scroll and tap a bar to see the time and value. The header and tabs stay in place. Touch the moving chart to stop it.
- **30 days** opens with seven days in view. Swipe to browse the month and tap a day to select it. A white outline marks the selected day. For CO₂, PM2.5 and tVOC, capsule lengths show the share of readings in each color zone. The percentages and thresholds appear above the chart.
- **Temperature, humidity and POA** show the daily low and high as colored dots. The white dot marks the average. A horizontal line marks 80% on the POA chart.
- **PMV** shows the daily average relative to zero. Orange bars extend upward, blue bars extend downward and green marks values near zero.
- **Zoom** by spreading two fingers over the part of the chart you want to explore. Pinch inward to see all 24 hours or all 30 days.
- **Switching periods** moves the tab highlight and restores the cursor and scroll position for that period. Both positions survive a visit to the information screen. The monitor loads the history in the background and can reuse a period it has already loaded.

## Select a reading or a gap {#selection}

<div class="screens">

[![No sample at 06:15. A grey dot marks the gap.](/screens/cgs1-gap.png)](/screens/cgs1-gap.png)
*No sample at 06:15. A grey dot marks the gap.*

[![Tap the bar at 07:00 to read 1,261 ppm.](/screens/cgs1-picked.png)](/screens/cgs1-picked.png)
*Tap the bar at 07:00 to read 1,261 ppm.*

</div>

You can select an empty slot to see when a reading was missed. The 24-hour chart shows `--`. The monthly chart says there are no readings for that day. A completely empty period displays a message. Even during warm-up you can review previous readings.

Leave the cursor on the rightmost interval to follow new data. Select an older point and it stays selected while it remains within the time window. Updates wait until your gesture and scrolling finish. The [local archive](../compare#daily-use) keeps 15-minute samples for up to 31 days.
