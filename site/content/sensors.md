# Sensors and history

The stock firmware keeps individual 15-minute readings for the last 24 hours and only daily lows and highs beyond that. Local Air keeps every 15-minute reading for up to 31 days, shows the same charts on the monitor and in a browser, and lets you [download them](./backup).

Tap a small card on the [home screen](./guide) to enlarge it. Tap the large value to open **About this reading**. The scale explains the colour and unit for the selected reading.

See how to [select a chart sample](./interface/history#selection) and [open the reading details](./interface/readings#details) on the CGS1 touchscreen.

| Card | Display units | Useful check |
| --- | --- | --- |
| CO₂ | ppm | Look for changes across a period when the room was occupied. |
| PM2.5 | µg/m³ | Check whether the fan is scheduled to run at this time. |
| tVOC | ppb, ppm or mg/m³ | Check the unit and any warm-up countdown before comparing values. |
| Temperature | °C or °F | Fixed offsets always use °C. |
| Humidity | % | Distinguish percentage points from relative changes. |

## Read a chart {#history}

1. On the CGS1, tap the chart icon beside the large reading. In the [web panel](./web), open **Overview** and click a card.
2. Choose **24 hours** to see 96 quarter-hour slots. A slot contains a sample taken at the boundary or up to six seconds before it. A live change at 10:07 may first appear at 10:15.
3. Choose **30 days** for daily ranges. The upper and lower values are the highest and lowest available samples for each local day. Today is still in progress.
4. Drag the chart and tap a column to inspect its time and value. In a browser, use **Tab** to focus the chart, then arrow keys, **Home** or **End**. Close with **Esc**, the cross or a tap outside.

<div class="screens">

[![24-hour CO₂ chart with the 09:00 sample selected](/screens/cgs1-co2-24h.png)](/screens/cgs1-co2-24h.png)
*24 hours · 460 ppm at 09:00*

[![30-day CO₂ chart with today’s minimum and maximum selected](/screens/cgs1-co2-30d.png)](/screens/cgs1-co2-30d.png)
*30 days · Today’s range is 460–1,269 ppm.*

</div>

A dot at the baseline of the web chart marks a missing sample. **No data** can occur during warm-up, a scheduled pause or an outage. Leave the device running through the next quarter-hour and check the clock if every sensor has gaps.

## Units and PM2.5 colours {#units-and-pm25-colours}

Open **Settings → Units** on the device or **Display** on the web to change temperature and tVOC units. Under **Settings → Standard**, choose the US or Chinese PM2.5 scale. This affects grades and colours. The underlying particle measurement stays in µg/m³.

## Adjust displayed readings {#offsets}

Open **Settings → Sensors → Offsets** or **Sensors** in the browser. Compare against a reference taken at the same time and place. Change one entry, save, then check **Overview**.

- A fixed temperature offset of `−0.5` changes 23.0 °C to 22.5 °C, even when the display later converts the result to °F.
- At 40% humidity, adding 5 percentage points gives 45%. A relative +5% gives 42%.
- For tVOC, enter a fixed adjustment in ppb. Temperature accepts only fixed adjustments.

Set an offset to zero to remove it. The recorder preserves each quarter's original sample and any correction active at the time. Earlier history keeps its previous correction. Hardware calibration and sensor resets are separate operations. To investigate a discrepancy, compare the raw value in [Diagnostics](./web#diagnostics).

## Schedule PM2.5 at night {#night}

On the CGS1, open **Settings → Sensors → PM2.5 sensor**. Enable the sensor to see the night settings. For a night pause, turn off **Measure at night**. For periodic measurements, turn it on and select an interval of 15, 30 or 60 minutes, or choose **Continuously**.

Use **Same time as the screen** to share the night window, or set separate hours. The shared hours still apply when the display stays on at night. A 60-minute interval can leave gaps on the 15-minute chart. Check the schedule before treating these gaps as a fault.

Before changing several settings, save a [backup](./backup). See [Troubleshooting](./troubleshooting) if readings remain unavailable.
