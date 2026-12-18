# Qingping CGS1 performance comparisons

[CPU and Mali-400 on the device](GPU.md) · Comparison of egui with software rendering, OpenGL ES 2.0, and GBM buffers.

December 15, 2026. Both renderers processed the same sensor snapshots and the same release events. Time was measured until the buffer was ready in memory. Physical output to the LCD was not part of this comparison. The order of individual load measurements in each run was A, B, B, A. The comparison test rig sources were deleted after egui was chosen. The current method for measuring the first transition is described in the [README](../README.md).

## Results from December 15, 2026

| Metric | Slint, run 1 | egui with cache | Slint, run 2 | egui direct |
| --- | ---: | ---: | ---: | ---: |
| First frame, range across two launches, ms | 37–41 | 299–309 | 45–46 | 240–244 |
| CPU, % of a core at one update per 2 s | 2.9 | 3.3 | 2.5 | 2.0 |
| RSS during periodic updates, MiB | 5.0 | 12.9 | 5.0 | 7.9 |
| Peak RSS over the entire run, MiB | 5.0 | 22.8 | 5.1 | 17.8 |
| Periodic update, median, ms | 63.0 | 68.1 | 54.1 | 38.4 |
| Rapid series, median, ms | 32.7 | 35.4 | 31.9 | 17.5 |
| Programmatic switch, median, ms | 32.8 | 50.3 | 32.5 | 16.9 |
| Finger release to frame, median, ms | 35.7 | 59.4 | 34.6 | 21.9 |
| After the first pass, median, ms | 36.8 | 57.1 | 35.4 | 20.2 |
| Maximum over 12 physical releases, ms | 46.1 | 143.3 | 39.6 | 120.1 |

**The choice for the next version is egui direct.** In direct rendering mode, updates after the first pass are faster than with Slint. The spread before warm-up is significant. At the start of the second run, egui took 103, 120, 80, and 52 ms for the first four real switches. The average across all 12 taps, including first transitions, was 43.6 ms for egui and 35.1 ms for Slint. The current version has verified pre-rendering of five cards.

On the device, 15 frames were checked, five per variant. The hashes matched after copying. The two egui modes produced small differences in the icon area, 881 pixels on each frame. The Slint control on Mac matched ARM byte for byte. Of the five egui-with-cache frames, four matched, and one differed in three color channel values by at most 2 out of 255.

## Memory snapshots with the LCD active, December 15, 2026

RSS and PSS totals from `/proc/PID/smaps`, KiB. In two-process rows, the values for the display and the sensor service are summed. The web dashboard is not included in these numbers.

| Snapshot | RSS | PSS | Observation time |
| --- | ---: | ---: | --- |
| SnowApp after return | 53,568 | 51,045 | 20:18:07 |
| egui and collector before the battery test | 34,700 | 34,684 | 20:19:27 |
| egui and collector after USB connection | 38,868 | 38,852 | 20:21:57 |
| egui with MQTT settings and updated collector, MQTT off | 37,980 | 37,968 | 20:35:47 |

Uptime and open pages differed. Assessing sustained load requires separate runs with identical scenarios. The Mali driver showed 9,400,320 bytes in the `mali_mem` column for the running SnowApp. After it exited, the old PID's line remained in `/sys/kernel/debug/mali/gpu_memory`, and when the PID was reused, even the name changed. In the last snapshot, the total across three old PIDs reached 28,045,312 bytes. There were no lines with PIDs of running Rust processes. The total for old PIDs must not be attributed to them or added to RSS.

When egui and a second software renderer ran simultaneously in ARM tests, the kernel recorded a cache size of 6140 KiB against a threshold of 6144 KiB and killed several processes. The [update preview](../README.md#development-mode-on-the-lcd) was moved to the computer. The check with the live API and DRM reads passed without replacing the panel process.

## Standalone mode on the first-generation CGS1

December 15, from 513.90 to 574.33 s by kernel clock. During both reads, the flip-clock screensaver without numeric readings was active. Powered by the adapter, Wi-Fi connected, MQTT and PM2.5 off, TVOC warming up. Over 60.43 s, the poll counter increased from 253 to 283. 34 new frames were recorded. The PIDs and start times of all three processes did not change.

| Process | PSS at end, KiB | RSS at end, KiB | Share of one core |
|---|---:|---:|---:|
| Supervisor | 737 | 1,204 | 0.71 % |
| Collector | 1,086 | 1,656 | 1.37 % |
| Panel | 32,144 | 32,152 | 18.17 % |

Total 33,967 KiB PSS, about 33.2 MiB. The Mali driver reported 0 bytes on both reads. DRM buffer memory and overall kernel memory are not included in this figure. The [measurement script](../../tools/telemetry/src/measure.rs) reads smaps and stat over USB and does not launch an additional renderer. The command from the station directory is `sh ../tools/run.sh measure-appliance --seconds 60`. The result applies to this screensaver and load. A direct comparison with SnowApp under identical conditions and a 24-hour measurement have not been done yet.

## Flip clock redraw

On December 15 at 21:31–21:32, 32 consecutive snapshots of a real station, obtained over USB after TVOC warm-up, were replayed on Mac. The [comparison](../examples/saver_replay.rs) renders the reference frame at each step and compares it with the result of the new logic. The flip clock without numbers updates the indicators when the color changes, accounting for corrections. A date change, a minute change, animation, and waking from sleep remain separate reasons to update the display. Readings and acknowledgments from the panel continue to arrive.

In 28 of 32 measurement updates, no new frame was needed. All 32 resulting images and 145 intermediate animation frames matched the BGRA reference byte for byte. The share of skipped updates depends on reading fluctuations and thresholds. This is a frame comparison on Mac, and CPU usage on CGS1 with the new build has not been measured yet.

Replay on Mac from the `panel` directory for a local file with one `/v1/state` response per line in chronological order

```sh
cargo run --release --locked --offline --example saver_replay < "$samples"
```

## Flip clock after the panel change on CGS1

December 15, 2026. In all three intervals, the `saver=1` screensaver without numeric readings was active at both ends of the measurement. The command from `station` is `sh ../tools/run.sh measure-appliance --seconds 60`. Percentages are for one core, PSS is the total across three processes. The frame count is taken from panel acknowledgments, and acknowledgment boundaries may differ from the time the CPU counters were read.

| Session | Duration, s | Frames | Display CPU | Collector CPU | Supervisor CPU | PSS, KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Before update, PM2.5 off | 60.49 | 35 | 18.32 % | 1.41 % | 0.69 % | 38191 |
| Panel a4fb2ae0, PM2.5 on | 60.47 | 20 | 15.2 % | 2.25 % | 0.84 % | 38300 |
| Repeat with PM2.5 | 60.48 | 14 | 13.74 % | 2.22 % | 0.81 % | 38288 |

In all measurements, the panel PSS was 36,352 KiB and Mali showed 0 bytes. In both new measurements, five channels were running and MQTT was off. The first interval included the quarter-hour write at 22:30. The sensor set, their readings, the number of color changes, and the time since boot differed. A separate assessment of the optimization requires a repeat with identical load.

## Load with the display off

December 15, 2026, CGS1 on external power, Wi-Fi connected, MQTT and PM2.5 off. The night schedule 23:00–07:00 turned off the display on the `Sensors` page. At the start and end of each interval, the [meter](../../tools/telemetry/src/measure.rs) recorded `mode=Off`, brightness 5, and the same frame counter. In both cases `autosleep=off`, and the counter of successful suspend transitions stayed at zero.

| Panel | Time, s | Collector cycles | Panel CPU | Collector CPU | Voluntary main-thread context switches per second |
| --- | ---: | ---: | ---: | ---: | ---: |
| a4fb2ae0 · 8 ms sleep | 32.53 | 17 | 11.07 % | 1.48 % | 113.22 |
| c245b2f1 · timer-based input wait | 32.45 | 16 | 7.95 % | 1.48 % | 7.64 |

Panel process CPU dropped by 3.12 percentage points of one core, or about 28% relative to the initial value. This is a single short pair of measurements. The hourly TVOC baseline save fell within the second interval. Thread switches include I/O waits. Battery drain was not measured. The first attempt, with the auto-off menu open, was excluded from the comparison.

After the check, a4fb2ae0 was restored, the SHA-256 of the program and settings were verified, and the temporary panel was removed. The supervisor and collector kept running with the same PIDs 272 and 277.

A separate [loop test](../examples/idle_replay.rs) on ARM over 10.2 s produced 1249 iterations with the 8 ms sleep and 38 with event waiting. Both runs had 26 state checks, 11 backlight checks, and 3 ready signals. In this test, input events were simulated with local sockets.

## Installed 74dedf0a panel, December 16

In standalone mode with Wi-Fi connected, MQTT and PM2.5 off, and TVOC running, the [USB measurement](../../tools/telemetry/src/measure.rs) produced the following results. CPU is given as a percentage of one core, PSS is summed across three processes.

| Mode at interval boundaries | Time, s | New frames | Panel CPU | Polling CPU | Supervisor CPU | PSS, KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Display off, Menu, brightness 5 | 32.56 | 0 | 8.35 % | 1.44 % | 0.89 % | 38,268 |
| Flip clock, saver=1, brightness 766 | 60.52 | 13 | 9.22 % | 1.47 % | 0.83 % | 46,616 |

Process IDs and start times did not change. With the display off, the panel's main thread voluntarily switched context 7.92 times per second. In both measurements Mali showed 0 bytes, and there were no suspend transitions. The display content, backlight, frame count, and accumulated process memory differed. The comparison does not isolate the cost of any specific optimization.

### Swipes on the LCD

To reproduce, build the [observer](../examples/scanout_intervals.rs) for ARMv7, then run the [measurement](../../tools/telemetry/src/measure.rs) from `station`. When `Recording` appears, swipe between the readings and the quick menu, and leave the readings on the display at the end. Each repeat needs a new file.

```sh
(cd ../panel && cargo build --release --locked --offline --example scanout_intervals --target armv7-unknown-linux-musleabihf)
sh ../tools/run.sh measure-scanout --seconds 60 \
  --probe ../panel/target/armv7-unknown-linux-musleabihf/release/examples/scanout_intervals \
  --save target/swipe.log
sh ../tools/run.sh measure-scanout --trace target/swipe.log
```

In the one-minute measurement, the collector went through cycles 3777–3807. The start, with a transition through Wi-Fi and settings, was excluded. For the range 10.528–55.755 s, consecutive panel reports showed only Sensors and Quick in Active mode. The panel counter increased by 1866 frames, and the observer detected 1862 buffer swaps. Swap time was estimated as the midpoint of the interval between two DRM reads. The longest gap between the reads themselves over the minute was 11.32 ms.

Of the 1861 intervals, 19 pauses over 120 ms were counted separately, including gesture stops and the regular readings update every two seconds. Among the remaining 1842 intervals, the median was 17.25 ms, the 95th percentile 27.86 ms, and the maximum 119.93 ms. 158 intervals took longer than 25 ms. Touches were not recorded, so these delays cannot be definitively counted as dropped frames. The controller does not measure the time from physical touch to the image appearing.

During sustained motion, the panel deferred applying measurements. The largest observed lag was three cycles. At 45.65 s it was `cycle=3799 sample=3796`, and at 50.71 s it was already `cycle=3802 sample=3802`. At the end of the sample, the counters also matched. The measurement applies to the persistent `--station-panel` mode. The separate time-limited `--boot-panel` uses different data update conditions.

## History scrolling

On December 16, 2026, a [gesture replay](../examples/history_scroll.rs) was run on CGS1 in release mode for armv7-unknown-linux-musleabihf. For each series, four passes of 40 frames with a 15-pixel step were performed. In the sparse series, the first three quarters of the scale and every sixth interval of the remaining part are empty. The table shows the median and 95th percentile of the `Egui::render` call duration in milliseconds, excluding the first frame. The last column shows the number of frames longer than 16.667 ms out of 160, before and after the change.

| Period | Series | Before, p50 / p95 | After, p50 / p95 | Longer than 16.667 ms |
| --- | --- | ---: | ---: | ---: |
| 24 hours | Full | 54.31 / 65.24 | 5.71 / 10.79 | 160 → 3 |
| 24 hours | With gaps | 16.89 / 43.18 | 4.84 / 6.94 | 80 → 0 |
| 30 days | Full | 32.17 / 37.73 | 5.73 / 7.21 | 160 → 0 |
| 30 days | With gaps | 22.37 / 33.60 | 5.00 / 6.81 | 116 → 0 |

With only bar rendering disabled, the median for the full daily chart dropped to 14.12 ms. After switching to direct row fills with rounded ends, it measured 15.37 ms with the bars included. Reusing the header and toggle brought the final result to 5.71 ms. The scale still covers all 96 quarter-hours or 30 days. Data reads, touch handling, frame transfer to the LCD, and waiting for the display to refresh are not included in the measurement.

## Flip clock smoothness

On December 16, 2026, `Egui::render` duration was measured on the CGS1 in the [flip test](../examples/flip_clock.rs). Build it from the `panel` directory with `sh scripts/arm-cargo.sh build --release --locked --offline --example flip_clock`. The example runs on ARM without taking over the display. Each scenario is repeated four times for 26 frames at a 16.667 ms step. The initial screensaver render, transfer to the LCD, and waiting for the display to refresh are not included in the measurement. Readings and weather do not change during the test.

| Screensaver | Transition | Before, median / p95, ms | After, median / p95, ms | Over 16.667 ms |
| --- | --- | ---: | ---: | ---: |
| Without readings | 17:40 → 17:41 | 115.69 / 124.41 | 8.16 / 8.82 | 104 → 0 |
| Without readings | 23:59 → 00:00 | 120.65 / 128.38 | 10.52 / 11.77 | 104 → 0 |
| With readings | 17:40 → 17:41 | 40.32 / 41.85 | 8.35 / 9.02 | 104 → 0 |
| With readings | 23:59 → 00:00 | 45.27 / 50.77 | 10.58 / 11.87 | 104 → 0 |

The panel keeps the weather, labels, and indicators in the existing screensaver layer. When readings or colors change, it updates the bottom strip separately. As a flap rotates, runs of a single color are copied without interpolation. The rotation still lasts 400 ms. In the Mac preview, all 34 screensaver frames during an hour change matched the previous build byte for byte.

On the actual LCD, the [DRM observer](../examples/scanout_intervals.rs) recorded 4 buffer swaps in 453 ms at 15:02 and 24 in 412 ms at 15:13 on build `b7fe18f1`. Both times the screensaver without readings was running. The median interval between buffer swaps dropped from 146.2 to 17.4 ms, and the maximum from 161.5 to 30.2 ms. Timing was estimated from the midpoint of the interval between two polls. Each measurement observed one transition. A separate frame 551 ms after the second series is not included in the calculation.

## Settings and city scrolling

On December 16, 2026, the [gesture replay](../examples/settings_scroll.rs) on the CGS1 ran 40 steps of 11 pixels in each direction. To build the example with device resources from the `panel` directory, run `sh scripts/arm-cargo.sh build --release --locked --offline --features device-assets --example settings_scroll`. The timing includes motion handling, animation updates, and rendering to memory. The measurement does not cover the first frame when a page opens or output to the LCD. In the original measurement, resources were embedded in the program. In the final one, they were loaded from the device before the measurement started.

| Page | Scroll direction | Before, median / p95, ms | After, median / p95, ms | Over 16.667 ms |
| --- | --- | ---: | ---: | ---: |
| Settings | Down | 72.73 / 83.18 | 9.36 / 9.77 | 40 → 0 |
| Settings | Up | 73.30 / 83.58 | 8.65 / 9.74 | 39 → 0 |
| Cities | Down | 81.31 / 93.75 | 8.87 / 13.60 | 40 → 0 |
| Cities | Up | 81.57 / 93.26 | 8.22 / 9.56 | 40 → 0 |

With only shading disabled, the median for scrolling down dropped to 11.19 ms in the menu and 27.34 ms in cities. The [gradient](../src/ui/widgets.rs) is now computed per row. The [cache](../src/ui/scroll.rs) stores the fixed header and up to eight rows of the city catalog. Each row is checked for its label and selection mark. Network search results are still rendered with the request status and extra labels taken into account.

## Forecast scrolling

On December 17, 2026, the [gesture replay](../examples/forecast_scroll.rs) was run on the CGS1 across the forecast charts: weather and AQI, hourly and daily. Build from the `panel` directory: `sh scripts/arm-cargo.sh build --release --locked --offline --features device-assets --example forecast_scroll`. Each chart was scrolled four times for 40 frames at a 15-pixel step up to the 600-pixel limit. The table shows the median and 95th percentile of `Egui::render` in milliseconds. Meanwhile, the panel running on the device kept rendering its own screen.

| Chart | Before, p50 / p95 | After, p50 / p95 | Over 16.667 ms |
| --- | ---: | ---: | ---: |
| Hourly weather | 31.06 / 35.29 | 6.88 / 7.91 | 160 → 1 |
| Daily weather | 50.75 / 54.72 | 7.42 / 7.91 | 160 → 1 |
| Hourly AQI | 22.27 / 24.13 | 7.32 / 8.25 | 160 → 1 |
| Daily AQI | 32.14 / 34.42 | 6.95 / 7.55 | 160 → 1 |

Previously, every frame re-rasterized the entire chart with its weather icons. Now the [tile cache](../src/ui/strip.rs) renders the chart once in screen-wide strips and only copies the visible part while scrolling. The header and toggle are also copied while the toggle is stationary. The single long frame per chart, 27–52 ms, comes from the first render of the next tile. After scrolling, a 150 px wide shadow appears at the left edge of the chart, and labels and icons clipped by the edge fade into it. The shadow builds up over the first 150 px of scrolling, so it is absent at the start of the chart. The same shadow covers the bars and time labels in [history](../src/ui/history/chart.rs). Labels clipped by the right edge are hidden so that −10° does not read as 0°. The shadow blends the blue and red channels with a single 32-bit multiplication and skips plain background pixels. On December 18 on the CGS1, the median frame time without and with the shadow was 6.40–7.33 and 7.35–8.43 ms for forecast scrolling, and 5.97–6.18 and 6.54–6.57 ms for the 24 hours / 30 days toggle. The first version with per-byte blending cost 2.3–4 ms per frame. The [test](../src/ui/strip/tests.rs) compares cached frames against direct rendering at offsets across tile edges. Only isolated anti-aliasing pixels at icon edges differ. The mechanism is shared, so other screens with horizontal scrolling can use it too.

## Screen transitions

On December 17, 2026, the [transition replay](../examples/page_slide.rs) was run on the CGS1 between the main screen, menu, display settings, city selection, and history chart. Build from the `panel` directory: `sh scripts/arm-cargo.sh build --release --locked --offline --features device-assets --example page_slide`. Each transition was repeated four times, with frames at a 16.667 ms step until the 220 ms slide ends. The table shows the median and 95th percentile of `Egui::render` for slide frames and the median of the first frame, which still shows the previous screen, in milliseconds. The last column shows the number of slide frames over 16.667 ms out of 52 before the change and out of all frames after. History is empty in the measurement. Meanwhile, the panel running on the device kept rendering its own screen.

| Transition | Before, p50 / p95 | After, p50 / p95 | First frame, before → after | Over 16.667 ms |
| --- | ---: | ---: | ---: | ---: |
| Main → menu | 11.73 / 12.89 | 4.87 / 6.40 | 115.25 → 28.47 | 0 → 0 |
| Menu → display | 23.21 / 24.70 | 4.86 / 5.80 | 30.85 → 37.45 | 51 → 0 |
| Display → menu | 11.71 / 12.40 | 4.86 / 5.88 | 23.27 → 29.08 | 0 → 0 |
| Menu → city | 16.91 / 18.48 | 4.73 / 6.09 | 25.05 → 30.95 | 30 → 0 |
| City → menu | 11.65 / 12.17 | 4.75 / 6.21 | 22.99 → 28.56 | 0 → 0 |
| Menu → main | 11.39 / 14.41 | 4.37 / 6.11 | 51.62 → 26.11 | 0 → 0 |
| Main → history | 8.30 / 10.85 | 5.06 / 6.20 | 36.87 → 22.05 | 0 → 0 |
| History → main | 11.24 / 12.83 | 4.39 / 6.16 | 51.14 → 25.69 | 0 → 0 |

Previously, every slide frame redrew the new screen through egui. The first frame's time also counted toward the animation: after 115 ms to open the menu, the slide was already 94% complete. Now the [transitions module](../src/ui/transition.rs) renders the new screen once, stores it, and in the remaining frames only assembles rows from the two saved frames. The slide starts after the first frame if that frame took no more than 100 ms. The new screen is redrawn if the page, scroll position, display mode, power window, or save error changed during the slide. Other changes, such as new readings, appear in the first frame after the slide. The first frame became 4–6 ms longer because of copying the frame to memory.

Opening the menu from the main screen and returning took 115 and 52 ms because the [background layer](../src/ui/layers.rs) was stored as a single instance. The menu and cards evicted each other and were redrawn in full. Now the panel also keeps the previous layer, which takes up to 4 MB of RAM. The card layer is reset on new readings and network changes, as before. The very first menu display after startup still takes about 230 ms. The [test](../src/ui/transition.rs) compares a mid-slide frame against direct rendering, and [another test](../src/ui/tests.rs) checks the return to the main screen via the saved layer.

## Page-turn effects

On December 17, 2026, the same [replay](../examples/page_slide.rs) was run on the CGS1 for three effects: slide, overlay, and parallax. Besides screen transitions, it now also drags a finger across the main pages. 39 positions from the sensors to the quick menu and the same number past the edge during a pass-through swipe were measured, each four times. The run directory is created with `mktemp -d`, and `adb push` copies the file into it, because `adb push` does not accept a file path on this device.

The table shows the median of slide frames in milliseconds for forward and backward transitions, and for the swipe, the median, 95th percentile, and maximum. The first frames of transitions did not change, at 21–42 ms, same as for the slide.

| Effect | Forward transition | Backward transition | Swipe p50 / p95 / max |
| --- | ---: | ---: | ---: |
| Slide | 4.5–5.0 | 4.4–4.6 | 7.2 / 9.5 / 10.2 |
| Overlay, first version | 5.9–6.6 | 12.4–13.1 | 12.5 / 17.8 / 19.4 |
| Overlay | 5.7–6.2 | 9.8–10.4 | 10.4 / 13.9 / 15.0 |
| Parallax, first version | 6.3–6.5 | 12.0–12.2 | 12.4 / 16.8 / 18.4 |
| Parallax | 5.3–5.9 | 7.5–8.1 | 9.5 / 11.2 / 11.6 |

In the first version, the overlay produced 26 of 156 swipe frames over 16.667 ms, and parallax produced 12. The lower page was dimmed with three multiplications per pixel, and the scale table stored `Option<usize>`. Now [dimming](../src/ui/effect.rs) takes two multiplications, with the blue and red channels computed together in separate 16-bit fields. The table stores `u16`, and parallax without scaling copies a row without the table. After this, no slide or swipe frame lasts longer than 16.667 ms. The backward transition costs more than the forward one because at the start the lower page is almost fully exposed, so nearly the entire screen has to be dimmed.

## 24 hours / 30 days toggle

On December 17, 2026, the [tap replay](../examples/history_tabs.rs) was run on the CGS1 on the period toggle of the CO₂ chart with filled series for a day and a month. Build from the `panel` directory: `sh scripts/arm-cargo.sh build --release --locked --offline --features device-assets --example history_tabs`. Each direction was repeated four times, with frames at a 16.667 ms step until the toggle stops moving. The table shows the median and 95th percentile of `Egui::render` in milliseconds for all animation frames except the first, and the median of the first frame. The last column counts frames over 16.667 ms, including the first ones.

| Transition | Before, p50 / p95 | After, p50 / p95 | First frame, before → after | Over 16.667 ms |
| --- | ---: | ---: | ---: | ---: |
| 24 hours → 30 days | 15.57 / 15.99 | 5.93 / 6.02 | 15.82 → 6.33 | 3 → 2 of 48 |
| 30 days → 24 hours | 15.41 / 15.61 | 5.93 / 6.08 | 15.76 → 6.10 | 0 → 0 of 37 |

While the toggle was moving, the panel did not copy the saved chart header and instead drew the whole header and toggle through egui, about 10 ms per frame. Together with output to the LCD, the frame did not fit within 16.7 ms. Now, during movement, the header comes from the [layer](../src/ui/layers.rs) of either period, since it does not depend on the period. The [toggle](../src/ui/segments.rs) is assembled from two pre-rendered strips: a track with gray labels and a solid highlight with white labels. Each frame copies rows and anti-aliases the highlight edges by pixel coverage. Labels change color where the highlight covers them instead of fading as a whole. The two remaining long frames, 44 and 22 ms, occur on the first toggle after the panel opens, which prepares the strips and the 30-day chart layer. The [test](../src/ui/history/chart/tests.rs) compares a mid-motion frame against direct rendering: rows outside the toggle match byte for byte, and the highlight edges differ by no more than one pixel.

## USB Screenshot

On CGS1, `/dev/fb0` is not shown on the LCD. The panel outputs frames through its own DRM buffers, so reading fb0 returns zeros. The [screenshot utility](../examples/scanout_snapshot.rs) takes the buffer the controller is displaying at that moment, maps it into memory read-only, and saves a 720 × 720 PNG. It does not touch the mode, backlight, or input. It requires root privileges, which `adb shell` has. The second argument sets the capture time in Unix milliseconds, for example half a second before a quarter-hour boundary. The destination file must not already exist. Keep the wait in an open `adb shell`. CGS1 terminates a process started via `nohup … &` along with the adb session, which is how the 11:30 screenshot on December 17 was lost.

```sh
(cd ../panel && sh scripts/arm-cargo.sh build --release --offline --locked --example scanout_snapshot)
T=$(adb shell 'mktemp -d /tmp/air-snap.XXXXXX' | tr -d '\r')
adb push ../panel/target/armv7-unknown-linux-musleabihf/release/examples/scanout_snapshot "$T/"
adb shell "$T/scanout_snapshot $T/screen.png"
adb pull "$T/screen.png" target/screen.png
adb shell "rm -rf $T"
```
