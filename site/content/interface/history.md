<script setup>
import LcdClip from "../../.vitepress/theme/LcdClip.vue"
</script>

[← Touchscreen tour](../interface.md)

# History charts {#history}

Stock CGS1 firmware already offers both periods. In Local Air you can explore each one independently. Tap the chart icon on the large card. The first time you open each tab, the monitor selects the latest available reading.

**Compared with the stock firmware**

- Each tab keeps its own scroll position and selected bar, also after a visit to the help screen.
- Each 15-minute point holds readings taken at the same moment. The stock app mixed values of different ages.

<div class="screens">

<LcdClip clip="history" caption="Switch tabs to see the same sensor at two time scales." />

[![Daily CO₂ range from 460 to 1,269 ppm.](/screens/cgs1-co2-30d.png)](/screens/cgs1-co2-30d.png)
*Daily CO₂ range from 460 to 1,269 ppm.*

</div>

- **24 hours** contains 96 slots spaced 15 minutes apart. Swipe horizontally to scroll and tap a bar to see the time and value. The header and tabs stay in place. Touch the moving chart to stop it.
- **30 days** shows the highest and lowest readings for each local day. The upper dot marks the maximum, the lower dot the minimum. The figures above the plot follow that order from left to right. Today’s range grows as readings arrive.
- **Switching periods** moves the tab highlight and restores the cursor and scroll position for that period. Both positions survive a visit to the information screen. The monitor loads the history in the background and can reuse a period it has already loaded.

## Select a reading or a gap {#selection}

<div class="screens">

[![No sample at 06:15. A grey dot marks the gap.](/screens/cgs1-gap.png)](/screens/cgs1-gap.png)
*No sample at 06:15. A grey dot marks the gap.*

[![Tap the bar at 07:00 to read 1,261 ppm.](/screens/cgs1-picked.png)](/screens/cgs1-picked.png)
*Tap the bar at 07:00 to read 1,261 ppm.*

</div>

You can select an empty slot to see when a reading was missed. Its value appears as `--`. A completely empty period displays a message. Even during warm-up you can review previous readings.

Leave the cursor on the rightmost interval to follow new data. Select an older point and it stays selected while it remains within the time window. Updates wait until your gesture and scrolling finish. The [local archive](../compare#daily-use) keeps 15-minute samples for up to 31 days.
