<script setup>
import LcdClip from "../../.vitepress/theme/LcdClip.vue"
</script>

[← Touchscreen tour](../interface.md)

# Home and gestures {#home}

**Compared with the stock firmware**

- The weather page moved to the left of the readings. In the stock firmware it sat between the readings and the menu, so settings took two swipes. Now one swipe left opens them.
- Three page transition effects and wrap-around swiping. The stock firmware has one transition and stops at the last page.
- You choose the main reading, and the choice stays after a restart.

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

See [Sensors and history](../sensors) for scales, units and corrections.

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
