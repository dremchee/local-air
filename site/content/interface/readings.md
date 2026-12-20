<script setup>
import LcdClip from "../../.vitepress/theme/LcdClip.vue"
</script>

[← Touchscreen tour](../interface.md)

# Reading details {#details}

Tap the large number or its unit on the home page, or the **i** button on a chart. The information screen explains the **current** reading. It shows the unit, rating, coloured scale, threshold labels and a pointer. The same thresholds determine the colours on cards and charts before rounding.

**Compared with the stock firmware**

- Help shows the full Qingping description of each reading and scrolls.
- The PM2.5 standard, US or Chinese, switches right from the help screen.
- Temperature and humidity share one comfort diagram. A contradictory label for dry air at 26.5–28 °C was fixed.

<div class="screens">

<LcdClip clip="explain" caption="Open the explanation and return to the selected 07:00 sample." />

[![The tVOC scale shows where 93 ppb falls.](/screens/cgs1-tvoc-legend.png)](/screens/cgs1-tvoc-legend.png)
*The tVOC scale shows where 93 ppb falls.*

</div>

**CO₂.** In the clip, the selected sample is 1,261 ppm. The information screen shows the live reading of 460 ppm. Back returns to 1,261 ppm at 07:00. On this scale 1,000 ppm is still green and 1,001 ppm is yellow.

**tVOC.** The reading, unit and scale use the same display setting. Change between ppb, ppm and mg/m³ in **Settings → Units**. The text below the scale explains what the sensor measures.

## Compare the two PM2.5 scales {#pm25}

Tap the standard at the bottom of the information screen. Switch between US and Chinese thresholds, then return to the chart. The selection and measurement remain the same, while the rating may change.

<div class="screens">

[![US scale · 6 µg/m³ is rated Good.](/screens/cgs1-pm25-legend.png)](/screens/cgs1-pm25-legend.png)
*US scale · 6 µg/m³ is rated Good.*

[![Chinese scale · The same 6 µg/m³ is rated Excellent.](/screens/cgs1-pm25-alt-standard.png)](/screens/cgs1-pm25-alt-standard.png)
*Chinese scale · The same 6 µg/m³ is rated Excellent.*

</div>

## Temperature, humidity and comfort {#comfort}

Temperature and humidity open the same diagram. The horizontal axis shows temperature and the vertical axis relative humidity. The dot places both readings in relation to the shaded comfort zone. Below the plot you can compare the winter and summer ranges.

<div class="screens">

[![The dot combines 22.2 °C and 40.9% relative humidity.](/screens/cgs1-temperature-legend.png)](/screens/cgs1-temperature-legend.png)
*The dot combines 22.2 °C and 40.9% relative humidity.*

[![PMV · The marker sits in the neutral band.](/screens/cgs1-pmv.png)](/screens/cgs1-pmv.png)
*PMV · The marker sits in the neutral band.*

</div>

**PMV** estimates thermal comfort from a paired temperature and humidity sample. Tap PMV on the enlarged temperature or humidity card to open its history.

**POA** estimates how occupants may perceive air quality from CO₂. The score decreases as CO₂ rises. Tap POA on the CO₂ card. Both calculated indices have their own charts and **i** screens when available.

<div class="screens">

[![The POA shortcut is below the chart button.](/screens/cgs1-indoor.png)](/screens/cgs1-indoor.png)
*The POA shortcut is below the chart button.*

[![POA · A score of 100 on the calculated scale.](/screens/cgs1-poa.png)](/screens/cgs1-poa.png)
*POA · A score of 100 on the calculated scale.*

</div>
