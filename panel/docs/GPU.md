# Mali-400 renderer on CGS1

December 18, 2026. An [egui renderer for OpenGL ES 2.0](../src/device/panel/gpu/renderer.rs) was tested on a physical CGS1 with an RK3128 and a 720 × 720 display. The driver reported `Mali-400 MP` and `OpenGL ES 2.0`. The offscreen comparison runs alongside the main panel. For LCD measurements, the supervisor temporarily hands the display over to a separate test build.

## Production panel

The [CGS1 display](../src/device/panel/mod.rs) requires the system glibc and Mali-400. The static startup screen precedes the first GPU frame. The `panel.health` file records `renderer=mali`, the frame count and `held=0` or `held=1`.

From the project root, after installing dependencies and the `rustup target add armv7-unknown-linux-gnueabihf` target, the following commands are available

| Command | Result |
| --- | --- |
| `make check-all` | Host checks and ARM target checks |
| `make installer` | Installer `target/release/local-air` with the GNU panel and the musl collector |
| `make panel` | In-RAM trial until reboot when a development slot is available |
| `make firmware-panel` | Production file `target/armv7-unknown-linux-gnueabihf/firmware/air-display` |

On an already running system, you can verify a standalone file with `sh tools/run.sh appliance-panel check --display PATH` and launch it via `sh tools/run.sh appliance-panel try --display PATH`. The `try` command places the slot in flash memory and leaves the next boot selection unchanged. To return to the baseline version, use `make panel-base`.

### Architecture and failure behavior

1. The CPU handles input, loads data, and computes chart geometry, layout, and egui triangles. The [renderer interface](../src/ui/gpu.rs) passes finished primitives and texture changes.
2. The [home screen](../src/ui/gpu_home.rs) draws current readings, the summary, quick settings, and swipes. The [menu](../src/ui/menu.rs), cities, [forecast](../src/ui/forecast/view.rs), [history](../src/ui/history/chart.rs), and toggles use GPU clipping and blending. The [clock](../src/ui/savers/gpu.rs) draws hands, digits, and the date flip from textures.
3. [Composition](../src/device/panel/gpu/live.rs) outputs a regular frame directly to GBM. The panel keeps the primitive list of the last frame until the next call. When a transition starts, the panel renders the previous page into a texture before the atlas is replaced or textures are deleted. During a transition, two textures are needed for the pages, and on interruption a third captures the composition already shown. After the transition, all three are freed. Each takes about 1.98 MiB. The logic is shared for slide, cover, parallax, dialogs, and keyboard slide-in.
4. [DRM output](../src/device/panel/gpu/mod.rs) waits up to 90 ms for a flip. If initialization or the first frame fails, startup fails. On a later rendering or scanout error, the process keeps its locked buffers and stops submitting frames and accepting touch input. The original sensor polling and web service continue. The System page reports `displayHeld`. After 10 seconds, and at least 130 seconds after its start, the panel exits once per session and the supervisor starts it again. This opens the driver anew, returns to the home page and ends web sessions. The restart waits for a transfer, backup or network change in progress. The delay after the start keeps it apart from an earlier panel failure, because two within 120 seconds return the CGS1 to the stock app. The same happens if the driver fails again during the restart. A later failure in the same session stays held. The restart has not been seen on a device yet. A pending flip may still complete. The last image can remain visible only while the controller keeps scanning out a valid buffer. A hung process is still subject to the supervisor watchdog.
5. Tests with the old cache and pixel readback are moved to [benchmark.rs](../examples/gpu_bench/benchmark.rs) under a separate Cargo feature `gpu-bench`. The main build with `gpu` does without it. The `lcd` profile has a separate directory for the test binary.

### Image verification

The `sh scripts/gpu-bench.sh --verify` command from the `panel` directory runs the [comparison](../examples/gpu_bench/verify.rs) on Mali over USB. It checks 58 frame pairs, including three swipe effects, a dialog interruption, the keyboard, 24-hour and monthly charts, four forecast variants, and three screensavers on date change. To reduce peak memory usage, pages and charts run sequentially in two processes. An early run of all scenes in a single process alongside the production panel was killed by the system due to low memory.

In the final check, 58 of 58 comparisons passed. The mean absolute error threshold across RGB channels is 2 out of 255. Up to 2% of pixels may deviate by more than 32 in any channel. The largest mean error was 0.97, on page shrink mid-swipe in Cover. In 3761 of 518400 pixels, the deviation exceeded 32. Anti-aliasing of scaled text differs from the software variant.

## Settings rows

`sh scripts/gpu-bench.sh --rows` [replays](../examples/gpu_bench/rows.rs) the automatic switch on the date and time page offscreen, next to the installed panel. It compares fading rows with a switch that moves only its knob on the same page. Each frame ends with `glFinish`, so the time covers layout and the Mali work, but not the wait for the display. Medians of three runs of 408 frames each, in milliseconds:

| Animation | p50 | p95 |
| --- | ---: | ---: |
| Switch alone, 3 rows | 4.19 | 5.06 |
| Switch alone, 5 rows | 5.89 | 7.09 |
| Date and time rows fading | 5.32 | 6.81 |

No frame with fading rows took longer than 16.667 ms; the longest was 9.4 ms. The software renderer needs about 20 ms for the same animation and 20–24 ms for the switch alone with five rows, because it paints the whole page every frame. The panel uses it only for previews and comparisons.

## Fragment shaders

`sh scripts/gpu-bench.sh --shader` [draws](../examples/gpu_bench/shader.rs) two full-rectangle fragment shaders offscreen, next to the installed panel, to see what effects of an [add-on](../../site/content/addons.md) could cost. Each frame ends with `glFinish`. One run of 120 frames each, in milliseconds:

| Shader | 180 × 180, p50 / p95 | 360 × 360, p50 / p95 | 720 × 720, p50 / p95 |
| --- | ---: | ---: | ---: |
| Plasma: a few sines | 3.0 / 4.1 | 4.3 / 5.1 | 9.0 / 9.8 |
| Fire: three octaves of noise | 6.7 / 7.5 | 18.0 / 18.6 | 62.0 / 62.5 |

The times leave out stretching a smaller result over the display, the rest of the page and the wait for the display. The pictures were not looked at. `sh scripts/gpu-bench.sh --load-build` builds the `--addon` mode, which runs the [effects add-on](../../crates/addon/examples/effects.rs) through the path of the panel offscreen: copy the benchmark as `ui-preview` and the add-on built for ARMv7 musl as `addon` into one directory on the CGS1 and run `./ui-preview --addon`. A whole frame took 16.6 ms at p50 and 20.9 ms at p95 with the plasma over the page, and 20.5 and 21.6 ms with the fire at 360 × 360. The add-on asks for a frame every 33 ms and got 27 a second. The pictures matched the simulator.

## LCD measurements

In [test mode](../examples/gpu_bench/lcd.rs), the same ARMv7 glibc process replays synthetic gestures first on the CPU, then on Mali. Each pair uses one sequence from the [shared scenarios](../examples/gpu_bench/scene.rs). After three warm-up frames, we measure 24 intervals between page flip completions. The table shows the rate in frames per second and the median interval in milliseconds.

| Scenario | CPU, fps | Mali, fps | CPU, ms | Mali, ms |
| --- | ---: | ---: | ---: | ---: |
| Brightness slider | 29.7 | 59.5 | 33.62 | 16.82 |
| Swipe from sensors to quick settings | 59.5 | 59.5 | 16.81 | 16.81 |
| Scrolling the 24-hour CO₂ chart | 59.5 | 59.5 | 16.81 | 16.81 |

The final run took 5.25 s. The maximum interval on Mali across all three scenarios was 16.98 ms. For history scrolling, the 95th percentile was 16.86 ms. For comparison, in the previous variant each frame first went to an intermediate texture. In that run, history scrolling yielded 51.0 fps and 33.70 ms at the 95th percentile. These are two short measurements under different background loads. They cannot guarantee a stable 60 fps during long-term operation.

The time includes frame preparation, submission to output, and waiting for the DRM event. The rate is calculated from the total duration of the intervals. In the original benchmark, the test returned an artificial error right after submitting a real page flip request. The panel waited for the event, restored software output, and showed a new frame on the CPU. The log showed `fallback=History(Day)`, `GPU_LCD_OK`, and, after returning to the original panel, `RESTORED`.

The supervisor allows 12 s for the first report. The scenarios get 8.5 s, and the remaining 3.5 s are reserved for panel startup. The first test, which loaded resources before each run, did not fit within the limit. Now both renderers take turns running three scenarios, each on a single interface instance.

## Battery test

On a CGS1 with USB connected, the `battery/current_now` field shows the battery current. To measure total power from the battery side, disconnect all external sources. Direct measurement on USB requires a separate wattmeter. The `current_ma` field in this device's temperature correction model contains voltage in mV and is not used for power calculations.

The [load scenario](../examples/gpu_bench/load.rs) launches an additional offscreen interface instance. The production panel continues to render the selected screen via Mali. The test replays a swipe, the 24-hour and monthly history, and the brightness slider without changing the physical backlight. After warm-up, each run draws 800 frames over 40 seconds at 20 fps. The CPU, Mali, Mali, CPU order partially compensates for gradual changes in background load. The test compares adding the same work to the running panel. The measurement includes the consumption of the entire board and display. It cannot be used directly to calculate battery life for the two firmware builds.

### Results for December 18, 2026

After a reboot, the CGS1 was running the persistent panel `42b8877c` from the baseline slot. In the first run on the menu page, the backlight varied between 40 and 50, so it is excluded from the power comparison. In the second run, the readings screen stayed active, with brightness at 793 out of 1000 across all 216 samples. In all recordings, both external sources are disconnected, the battery status is `Discharging`, and output goes through Mali. The second run's log is saved on the Mac in `station/recordings/gpu-42b8877c/fixed`.

| Load | Discharge current, mA | Device power, W | Test CPU time, s | Late frames out of 800 |
| --- | ---: | ---: | ---: | ---: |
| Before load | 465.5 | 1.872 | — | — |
| CPU, run 1 | 498.2 | 1.987 | 13.688 | 2 |
| Mali, run 2 | 492.8 | 1.967 | 5.388 | 0 |
| Mali, run 3 | 496.3 | 1.976 | 5.486 | 0 |
| CPU, run 4 | 499.8 | 1.986 | 12.335 | 1 |
| After load | 474.9 | 1.888 | — | — |

For the same 1600 frames, the CPU time of the additional process dropped from 26.023 to 10.874 s, by 58.2%. All four runs took 40 s each. Average power in the calculation windows was 1.986 W on the CPU and 1.972 W on Mali. The difference between adjacent runs was −19.4 and −9.4 mW in favor of Mali. Meanwhile, idle power rose by 16 mW between the start and end of the test. Over 216 polls, the current reading changed only 42 times. When the edges of all runs are included, the sign of the difference flips, giving +13 mW. **This measurement does not confirm consistent energy savings.**

Across both battery measurement runs, there was no production panel restart or fallback to the CPU. In the second run, at 730 seconds after Linux started, the panel's resident memory grew once from 40,028 to 48,284 KiB, around the time TVOC warm-up finished. At 910 seconds, it remained at 48,284 KiB. The cause of the growth has not been determined. A check at cycle 447 confirmed that all five sensors were working and 279 quarter-hour records were present. The check lasted about 15 minutes after reboot. Assessing long-term stability requires a longer run.

### Repeating the measurement

For the duration of the test, disable auto-brightness, choose a fixed level, and leave a single page open. Make sure the sleep timer and screensaver will not trigger before the measurement ends. From the `panel` directory, with the Local Air panel running, USB connected, and charge at 50% or higher, run `sh scripts/gpu-power.sh --arm`. Save the path after `Run` and wait for `WAITING`. Then, within five minutes, disconnect USB and any other power sources, leave the device on for 4 minutes 30 seconds under unchanged lighting, and do not touch the display. The [logger](../scripts/gpu-power-device.sh) runs in the device's memory. After reconnecting USB, you can restore the previous auto-brightness setting. Run the commands, replacing the path with the one obtained at launch.

```sh
run=target/gpu-cross/power.XXXXXX
sh scripts/gpu-power.sh --fetch "$run"
python3 scripts/gpu-power-report.py "$run"
```

The [report](../scripts/gpu-power-report.py) checks the discharge status and absence of external power in the log, the frame count, intervals, current screen, and brightness. In each load interval, the first five seconds and the last second are discarded. Average power is computed over the time between samples using the trapezoidal rule for the product of current and voltage. Current is polled once per second. The controller may repeat the same value several times, so the number of rows does not equal the number of independent measurements. Two 20-second windows without test load allow checking for drift.

## Offscreen comparison of the early prototype

These results were obtained with a separate test renderer. Its Gbm mode uses a cached layer during swipes, while the production panel builds up-to-date cards every frame.

Frame preparation time in milliseconds, median and 95th percentile. Each cell is one run of 80 frames after five warm-up frames. Lower is better. The target for 60 fps is 16.67 ms including all output stages.

| Scenario | CPU | Mali with readback to RAM | Mali with GBM buffer |
| --- | ---: | ---: | ---: |
| Display, toggling battery percentage | 23.31 / 23.49 | 42.33 / 43.64 | 6.15 / 7.14 |
| Brightness, moving the slider | 14.82 / 16.87 | 41.84 / 59.92 | 6.13 / 6.79 |
| Swipe from sensors to quick settings | 7.78 / 8.36 | 56.56 / 60.36 | 5.54 / 7.05 |
| Scrolling the 24-hour CO₂ chart | 6.02 / 6.36 | 55.80 / 61.19 | 7.81 / 8.71 |
| Scrolling the 30-day CO₂ chart | 5.88 / 6.38 | 55.78 / 68.86 | 7.28 / 7.73 |

For the first three rows, the average process CPU time per frame dropped from 21.91 to 3.66 ms, from 15.31 to 4.10 ms, and from 7.59 to 2.18 ms, respectively. In the GBM variant, one of 240 frames took longer than 16.67 ms. The prototype does not measure power consumption.

In the second run, the median on the "Display" page was 20.35 ms on CPU and 6.92 ms on Mali with GBM. For the brightness slider, we got 14.69 and 5.65 ms, and for the swipe, 7.72 and 5.52 ms. Across both runs, frame preparation sped up 2.9–3.8x on the "Display" page, 2.4–2.6x on the slider, and 1.4x on the swipe. The order is the same in both series: CPU, Readback, GBM. Run-to-run variation is especially noticeable on the "Display" page.

### History charts

The last two rows were measured in a separate run after charts were implemented for GBM. For the day view, we use 96 synthetic CO₂ values, and for the month view, 30 pairs of minimums and maximums. In both cases, we scroll the chart right and back in 15-pixel steps up to a 600-pixel offset. No new measurements arrive during the process.

The first version, with background fill on the CPU and per-column shadow drawing, took 9.71 ms for the day view and 9.21 ms for the month view. After moving buffer clearing to the GPU and switching to a smooth 30-segment gradient, the medians dropped to 7.81 and 7.28 ms. Average CPU time per frame decreased relative to the software renderer from 5.96 to 4.43 ms for the day view and from 5.86 to 4.12 ms for the month view. In a repeat run, the day view took 6.01 ms on CPU and 7.83 ms with GBM, and the month view took 5.95 and 7.20 ms. In all 320 GBM chart frames across the two runs, preparation took less than 16.67 ms.

### What exactly was measured

- [Scenarios](../examples/gpu_bench/replay.rs) use one ARMv7 release binary, the same data, the original CGS1 assets, and forward and backward motion steps. Time is measured around the `Egui::render` call. Touch events, startup, asset loading, building the first cache, the hardware buffer flip, and waiting for LCD scanout are not included.
- **Cpu** uses the standard `egui_software_backend`. This variant was measured under glibc along with the GPU. The regular firmware is built for musl.
- **Readback** draws egui triangles on an offscreen EGL surface. On displays with prebuilt software layers, it first uploads them to the GPU. The result is returned via `glReadPixels` into a regular BGRA buffer. One full frame takes 2,073,600 bytes. The difference between modes depends on format, synchronization, texture uploads, and copying.
- **Gbm** creates its own surface with rendering and scanout flags. Each frame includes `glFinish`, `eglSwapBuffers`, and locking and releasing the finished buffer. During a swipe, the CPU builds a 1440 × 720 layer once, and Mali selects the visible part of the texture and draws elements on top of it. Readings do not change in this series. Rebuilding the layer on data updates requires a separate measurement.
- **History** uses the [shared geometry and color calculation](../src/ui/history/plot.rs). In CPU and Readback modes, the panel draws columns directly in memory, caches the header and period switcher, and then shades the left edge of the finished frame. In GBM mode, the panel builds [egui shapes](../src/ui/history/chart.rs) every time for the columns, labels, header, switcher, and the semi-transparent gradient over the chart. Mali draws them in a single pass without returning pixels to the CPU. The comparison accounts for the difference in caching.

After each series, we separately compare the reference frame at step 19 against the software baseline. For GBM, we read its own locked buffer via DRM for verification only. We account for the actual row stride and replace the unused X byte with 255. For the first three scenarios, the mean absolute difference across four channels ranged from 0.0013 to 0.0054 on a 0–255 scale. A difference greater than 16 in at least one channel occurred in at most 14 of 518,400 pixels per frame. For history, we additionally checked steps 0 and 5 with a visible column selected. This covers three shadow states: absent, partial, and full. On six GBM chart frames, the mean absolute difference was 0.0078–0.0207. No discrepancies greater than 16 were found in any channel. The remaining frames were not checked pixel by pixel.

## Integration limitations

The [driver](../src/device/panel/gpu/egl.rs) is loaded from `/usr/lib/libMali.so` on the device. It lends the renderer [safe GLES calls](../src/device/panel/gpu/gles.rs), which check buffer sizes and indices before they reach the driver. The default EGL display did not open in the probe. The working variant uses GBM on `/dev/dri/card0`. The buffer has the XRGB8888 format and a row stride of 3072 bytes. The [current software output](../src/device/panel/display.rs) expects tightly packed 2880 bytes per row. The controller accepted both variants successfully in the same session.

Clamp-to-edge textures, 16-bit indices, and alpha blending are supported. Arbitrary paint callbacks, mipmaps, and other addressing modes are not supported. A long-duration run, all locales, and battery drain require separate measurements. Short frame rate measurements do not show the latency from touch to pixel brightness change.

## Reproduction

You need the [panel](../README.md) dependencies, Zig 0.14.1, an accessible Cargo cache, and the Rust target for system glibc 2.23. From the `panel` directory, run

```sh
rustup target add armv7-unknown-linux-gnueabihf
sh scripts/gpu-bench.sh
```

The first command installs the target, and the second only builds the example. To benchmark, connect one CGS1 over USB with ADB access and run

```sh
sh scripts/gpu-bench.sh --device
```

The [script](../scripts/gpu-bench.sh) pushes the example to a separate temporary directory, verifies the checksum, and deletes its copy after the run. The log stays on the computer in `panel/target/gpu-cross/results.log`. The success marker is `GPU_BENCH_OK`. The experiment does not install firmware or change brightness, settings, or autostart. The Cargo feature `gpu-bench` is disabled by default.

### Probe on the device display

To only build the test panel with the `gpu-lcd` feature, run `sh scripts/gpu-bench.sh --lcd-build`. To run it on a USB-connected CGS1 with Local Air supervision running and default paths, run from the `panel` directory

```sh
sh scripts/gpu-lcd.sh --device
```

The [script](../scripts/gpu-lcd.sh) saves a copy of the active trial build on the computer and verifies the hash. If the base panel is in use, it is already available on the device. The script creates a one-time request for the exact build in the session directory, uses [appliance-panel try](../../tools/appliance/src/panel.rs) to place a separate slot on flash, and temporarily switches the panel. The display and web panel restart, and demo data appears on the LCD. The collector continues polling. The slider test does not apply brightness settings. The build for the next boot does not change.

Wait for `GPU_LCD_OK` and `RESTORED`. After verifying the original version, the script deletes the test slot. The log and copies remain in `panel/target/gpu-cross/lcd.XXXXXX/`. If USB disconnects, supervision may leave the test panel running in software mode or start the base version. Before retrying, check `sh ../tools/run.sh appliance status`. To return to the original trial slot, pass the saved `previous` file to `sh ../tools/run.sh appliance-panel try --display PATH_TO_COPY`, and for the base slot, use `sh ../tools/run.sh appliance-panel base`.
