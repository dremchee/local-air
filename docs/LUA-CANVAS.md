# Lua and Canvas for Local Air

**Design of add-on API 2.** The [simulator and SDK](../sdk/README.md#write-the-screen-in-lua) run Lua add-ons with inline Canvas on a Mac. Fullscreen screens, animation and screensavers are proposals. A CGS1 accepts [declarative API 1 add-ons](../EXTENSIONS.md#what-works-today) only.

[First add-on](#first-add-on) · [Logic and state](#logic-and-state) · [Canvas](#canvas) · [Input and animation](#input-and-animation) · [Implementation plan](#implementation-plan)

API 2 is the programmable part of the [Local Air SDK](../EXTENSIONS.md). It lets a developer extend the firmware with their own logic and graphics. An author should be able to start with a sensor screen, change how it behaves and draw a custom instrument without learning Rust, managing a framebuffer or rebuilding the firmware. Aim for five minutes from a new project to the first change visible in the simulator. Keep API 1 available for authors who only need existing components.

| What the author wants | What to use | Who lays it out |
| --- | --- | --- |
| Stock readings, labels, lists and settings | A screen returning a tree of `ui` components | The panel uses the LCD UI kit |
| A custom gauge between two stock rows | A `ui.canvas` leaf in that tree | The panel places the leaf. The author draws inside it |
| A clock, custom dashboard or animated face | A fullscreen screen returning one 720 × 720 canvas | The author owns the drawing area. The panel owns navigation and system overlays |

A screensaver is a separate contribution with sleep and wake rules. A fullscreen screen stays a regular page until the owner explicitly selects a screensaver.

## First add-on

The SDK creates two files. The manifest gives the installer enough information to check compatibility and show requested access **before running Lua**. The screen title defaults to the add-on name.

`manifest.json`

```json
{
  "id": "home.air",
  "name": { "en": "My air", "ru": "Мой воздух" },
  "version": "1.0.0",
  "api": 2,
  "entry": "main.lua",
  "requires": ["lua", "ui"],
  "permissions": { "sensors": ["co2", "temperature", "humidity"] }
}
```

`main.lua`

```lua
local air = require("air")
local ui = air.ui

air.screen("climate", {
    view = function(ctx)
        return ui.column {
            ui.reading("co2", { size = "large" }),
            ui.row { ui.reading("temperature"), ui.reading("humidity") }
        }
    end
})
```

`lair new my-air --template lua` writes the gauge of the next section and `lair dev my-air` opens it in the simulator, which reloads it on save. The simulator has sliders for the readings, a clock, touch input, English and Russian, and missing, warming and stale samples. Saving a broken edit keeps the last good screen and points to the file and line.

Use the [same CLI](../EXTENSIONS.md#proposed-workflow) for JSON and Lua. Include completion and type hints for the editor, a searchable component gallery, a single API reference generated from the capability definitions, and small projects with deterministic fixtures. Preview uses simulated actions. Device installation is always explicit.

### Add-on contract

- Keep the API 1 parser and examples intact. Select the parser by `api` before checking version-specific fields. An old base rejects API 2 cleanly. Never execute a script found in an API 1 folder.
- For the first API 2 profile, require the fields above. `entry` names a UTF-8 Lua source file inside the package. Reuse the existing ID, version, locale and path checks. Additional files belong in `assets/`. Start with add-on SVGs. Fixtures and tests stay on the computer.
- `requires` names features provided by the host. Add `canvas`, `fullscreen`, `animation`, `history.open` or `screensaver` when used. Unknown requirements block activation. Permissions restrict data and actions within those features. An installed feature never grants access on its own.
- Run the entry once per instance in an isolated registration phase. Allow only declarations, local calculations and loading the built-in `air` module. Collect screens, settings, quick tiles, subscriptions and optional savers. Reject duplicate IDs, unknown references, invalid defaults, unavailable capabilities and undeclared inputs. Freeze the declarations for that instance. No live inputs, writes or external effects during registration.
- Keep names stable across reloads. Address a screen as `home.air/climate`. Preserve compatible settings and hidden screens by ID using the [existing registry](../panel/src/app/packages.rs). Validate the candidate before swapping it in. Repeating a registration must produce the same declarations. An add-on that needs no screen may register only logic once background execution is supported.

## Logic and state

The next example replaces `main.lua` in the first add-on. A threshold changes an on-screen message. Tapping the gauge switches between the current reading and its limit. The built-in settings page edits the limit. Add `"canvas"` to `requires` and keep the original sensor permissions.

```lua
local air = require("air")
local ui = air.ui
local show_limit = false

air.settings {
    limit = ui.number {
        label = { en = "CO2 limit", ru = "Порог CO2" },
        min = 600, max = 2000, step = 50, default = 1000, unit = "ppm"
    }
}

local function gauge(c, ctx)
    local value = ctx.sensors.co2.value
    local limit = ctx.settings.limit
    local x, y = c.width / 2, c.height / 2
    c:arc(x, y, 130, 135, 270, { color = "#343434", width = 14 })
    if value then
        local sweep = 270 * math.min(1, math.max(0, value / 2000))
        local color = value >= limit and "#FF825E" or "#58D68D"
        c:arc(x, y, 130, 135, sweep, { color = color, width = 14 })
    end
    local number = show_limit and limit or value
    c:text(x, y, number and string.format("%.0f", number) or "--",
           { size = 72, align = "center" })
    local label = show_limit and { en = "Limit, ppm", ru = "Порог, ppm" } or "ppm"
    c:text(x, y + 66, label, { size = 26, align = "center" })
    c:hit("gauge", x - 130, y - 130, 260, 260)
end

air.screen("climate", {
    view = function(ctx)
        local co2 = ctx.sensors.co2.value
        local rows = { ui.canvas { width = 660, height = 340, draw = gauge } }
        if co2 and co2 >= ctx.settings.limit then
            rows[#rows + 1] = ui.text { en = "Air the room", ru = "Пора проветрить" }
        end
        rows[#rows + 1] = ui.row { ui.reading("temperature"), ui.reading("humidity") }
        return ui.column(rows)
    end,
    tap = function(ctx, event)
        if event.id == "gauge" then show_limit = not show_limit end
    end
})
```

### What a callback receives

Each event and its resulting view share an immutable snapshot. Coalesce changes before building the next visible frame. A callback may retain a copied scalar. The host releases snapshot and drawing handles when the callback finishes.

| Field | Contract |
| --- | --- |
| `ctx.sensors[key]` | Declared reading with `status`, `value`, `unit` and `age_s`. Status is `ok`, `warming`, `missing` or `stale`. Only `ok` carries a finite numeric value. Unknown age is `nil`. Use corrected canonical units for logic, including °C for temperature and ppm for CO2. Stock readings apply the owner's display units once |
| `ctx.settings[id]` | Validated add-on value. Toggle is boolean, choice is an option ID, number is numeric, time is local `HH:MM`, text is UTF-8 |
| `ctx.locale`, `ctx.clock` | Locale and formatted local `time` and `date` in the owner's preferences. When the clock is invalid, `valid` is false and both strings are absent |
| `ctx.sources[name][field]` | Later, a reading from an owner-bound connection with the same freshness rules. No URLs or credentials in the snapshot |
| `ctx.device`, `ctx.history` | Later, explicitly requested device fields and bounded history windows with gaps. Keep raw diagnostics and database access private |

When a page becomes visible the host sends a fresh snapshot. A declared but disconnected sensor still has a status. Reading an undeclared key produces a permission error. A missing reading must never become zero or an “all clear” message.

### Declarations, events and actions

| Proposed API | Semantics |
| --- | --- |
| `air.screen(id, spec)` | Register a localized optional `title`, a required `view(ctx)` and optional lifecycle, input and animation handlers |
| `ui.column`, `ui.row`, `ui.grid`, `ui.text`, `ui.reading`, `ui.icon` | Build the [existing screen elements](../EXTENSIONS.md#what-works-today). Arrays preserve child order. Use bilingual tables for labels and plain strings for locale-independent values |
| `air.settings { ... }` | Map IDs to `ui.toggle`, `ui.choice`, `ui.number`, `ui.time` or `ui.textInput`. Reuse API 1 constraints and native editors. Optional numeric `order` sorts rows, then ID breaks ties |
| `air.quick(id, spec)` | Register an API 1-style `open` or `toggle` tile referencing a local screen or toggle. Use the stock grid |
| `air.on("sensor.co2", fn)`, `air.on("setting.limit", fn)` | Call `fn(ctx, event)` on a changed value or status, with `event.previous` and `event.current`. Supply the first sample with no previous value. Use `view` alone when a display only depends on data |
| `air.open(id)`, `air.back()`, `air.openHistory(key, period)` | Queue navigation requests from an event handler. History requires `history.open`, an allowed sensor and action, and a supported period. Back restores the prior page |
| `air.invalidate()`, `air.log(message)` | Schedule one redraw or write a bounded diagnostic. State changes after input, data, settings or timer callbacks already schedule a redraw |
| Later, `air.timer.after`, `air.timer.every`, `air.storage.get/set`, `air.notify` | Cancellable timers in seconds, quota-limited per-package JSON state and rate-limited, permission-checked notifications. No catch-up bursts after sleep |

Only event and lifecycle handlers may request actions. A handler queues them through the SDK. The host checks the entire batch against the current grants and revision before dispatch. For example, `air.openHistory("co2", "24h")` needs `"history.open"` in both `requires` and `permissions.actions`, plus `"co2"` in `permissions.sensors`.

Local variables live until reload, disable or worker restart. The host owns settings. Durable script state needs its own version and migration policy. Keep it separate from settings and never persist every animation frame.

For example, this optional handler logs one transition when CO2 reaches the limit. Append it to the gauge example. An unavailable sample breaks continuity. A notification would additionally need permission, a cooldown and a lower reset threshold.

```lua
air.on("sensor.co2", function(ctx, event)
    local before = event.previous and event.previous.value
    local now = event.current.value
    local limit = ctx.settings.limit
    if before and now and before < limit and now >= limit then
        air.log("CO2 crossed the limit")
    end
end)
```

Use named sources for HTTP JSON and Home Assistant through a host service. The owner maps fields to entities once. A later Rooms example computes the temperature difference only while both readings are fresh. Preview, trial and replay must never control appliances. Real control requires a separate permission design.

## Canvas

The worker calls `draw(c, ctx)` on each canvas returned by `view(ctx)` and records drawing commands and touch regions. The logical dimensions are known before layout, so the worker needs no round trip to the renderer. Rust validates the complete output before replacing the previous frame. No script runs inside a paint call.

- `ui.canvas { width, height, draw }` defines a logical coordinate system. The origin is at the top left, x increases to the right and y down. Use finite numbers. Dimensions must be positive. Paint in submission order.
- The [current panel](../extensions/air-addon-ui/src/lib.rs) gives an add-on 660 × 570 under a header and 660 × 610 in the home carousel. For an inline canvas, reserve its aspect ratio at the allocated width. Fit uniformly and center when constrained. Clip to the canvas and its ancestors. Other children continue to use normal layout.
- A fullscreen view returns a single 720 × 720 canvas. It can omit the normal header and status bar. System alerts, confirmation dialogs and the exit gesture always take priority. Show the owner how to exit on first use.
- Coordinates, font sizes and stroke widths use logical pixels. Colors are `#RRGGBB` or `#RRGGBBAA`. Angles are degrees clockwise from the positive x axis. Arc arguments are start and signed sweep. Text defaults to the stock font, white, left aligned and vertically centered. `align = "center"` centers on both axes.

| First commands | Meaning |
| --- | --- |
| `c:clear(color)` | Fill this canvas only |
| `c:line(x1,y1,x2,y2,pen)`, `c:arc(x,y,r,start,sweep,pen)` | Stroke with `{ color, width }`. Zero sweep draws nothing |
| `c:rect(x,y,w,h,style)`, `c:circle(x,y,r,style)` | Style accepts `fill`, optional stroke `pen` and a corner radius for rectangles |
| `c:text(x,y,value,style)` | Draw a value or localized label with `size`, `align` and `color`. Check glyph coverage before display |
| `c:icon(file,x,y,size)` | Draw a validated add-on SVG from its top left. Cache by add-on revision, path and raster size |
| `c:hit(id,x,y,w,h)` | Declare a unique rectangular target on this screen. The last painted matching target wins |

Extend the command set in measured steps. First add `save`, `restore`, `clip`, `translate`, `rotate`, `scale` and opacity with a bounded stack. Then add polygons, paths, curves, ellipses, gradients, raster images, text measurement and wrapping, and `c:widget(x,y,node)` for placing a native component. Text metrics must match the panel. Keep recursive canvases out of placed components. Gate optional commands on advertised capabilities.

## Input and animation

The following alternative `main.lua` draws a fullscreen clock. Set `requires` to `["lua", "ui", "canvas", "fullscreen", "animation"]` and `permissions.sensors` to `[]`. Tapping the dial pauses or resumes the moving marker. Static clocks can omit `fps` and `frame` and rely on formatted clock changes.

```lua
local air = require("air")
local ui = air.ui
local angle, paused = 0, false

air.screen("clock", {
    fullscreen = true,
    fps = 30,
    frame = function(ctx, dt)
        if paused then return end
        angle = (angle + dt * math.pi / 30) % (2 * math.pi)
    end,
    tap = function(ctx, event)
        if event.id == "dial" then paused = not paused end
    end,
    view = function(ctx)
        return ui.canvas {
            width = 720, height = 720,
            draw = function(c, ctx)
                c:clear("#101010")
                c:text(360, 330, ctx.clock.time or "--:--", { size = 136, align = "center" })
                c:text(360, 440, ctx.clock.date or "", { size = 32, align = "center" })
                local x, y = 360 + 300 * math.sin(angle), 360 - 300 * math.cos(angle)
                c:circle(x, y, 10, { fill = "#FF825E" })
                c:hit("dial", 60, 60, 600, 600)
            end
        }
    end
})
```

### Scheduling and gestures

1. Register once, then deliver `show(ctx)` when a page becomes active. Run handlers serially per add-on. Apply validated action requests after a successful handler. Run `view` and `draw` without effects. Build a frame on first show and when inputs change. Cache it between updates.
2. The panel decides whether a touch was a system gesture before emitting `tap(ctx,event)`. Use the layout, clip and transforms of the displayed frame for hit testing. Invert the transform to report local `event.x`, `event.y` and `event.id`. Capture the target ID at touch-down. On release, require the same target under the finger in the same add-on revision and view. A new animation frame alone does not cancel a tap. Cancel on navigation, removal or reload. Never turn a swipe into a tap. Add hold, drag and cancellation after testing gesture conflicts.
3. Fullscreen pages retain carousel swipes and a host-reserved back gesture, including while Lua hangs. Prototype a swipe down from the top edge and verify it on hardware. The owner can disable add-ons from the stock menu without Wi-Fi.
4. `fps` requests an upper bound. The clock requests 30 fps for the experiment. Deliver `frame(ctx, dt)` with elapsed monotonic seconds capped by the host, reset the baseline on resume and skip missed ticks. Keep wall time separate. Prefer host interpolation for simple transitions. Test easing and an explicit animation pause API after profiling.
5. On `hide(ctx)`, stop animation, timers and ordinary subscriptions. Cache the last frame for transitions. Resume with the latest snapshot. Stop hidden work even if a handler fails. A future background capability needs explicit consent and separate limits. A threshold handler in the first prototype therefore runs only while its add-on is visible.
6. `air.screensaver(id, spec)` reuses the fullscreen drawing and animation contract. The host manages selection, fade, brightness, night schedule and sleep. Store add-on saver IDs separately from the [stock screensaver preference](../panel/docs/SCREENS.md#compatibility-and-on-device-testing) to protect calibration on rollback. The first wake touch belongs to the system. Disable, uninstall or reload cancels all old subscriptions and pending requests.

## Execution and recovery

```text
collector → host snapshot → isolated Lua worker → component tree + drawing commands
                                      ↓                         ↓
                             requested actions        validate and lay out in Rust
                                      ↓                         ↓
                           host permission checks     display + matching hit regions
```

Keep the collector independent. The panel owns [layout and rendering](../panel/docs/UI.md), navigation and alerts. The worker receives only declared inputs. Exchange bounded, versioned messages carrying add-on ID, revision, view ID and frame sequence. Drop obsolete replies and coalesce pending snapshots. Never block a swipe, a stock screen or a sensor poll on a worker reply.

- Prototype a separate worker process with a fresh interpreter per active add-on. Compare memory and restart cost on ARM before settling on process count. A crash must leave other add-ons usable. Disable executable add-ons on builds that cannot enforce isolation.
- Load source only. Expose a small allowlist of language functions and `require("air")`. Exclude arbitrary module loading, bytecode, filesystem, native libraries, network, shell, OS and debug access. Restrict inherited descriptors and host privileges. Keep secrets out of errors, logs and exports.
- Bound instruction count, elapsed time, allocator use, event rate, queued messages, output bytes, node count, drawing commands, vertices, text and asset dimensions, hit regions and texture memory. Validate numeric ranges, paths, stack balance and action permissions on the host. Apply limits during registration and preview too. Publish measured limits in device capabilities.
- Install into staging. Check schema, fonts, SVG decoding, registration and first render before replacing a working revision. Keep the previous add-on and compatible values until confirmation. Reject partial uploads and incompatible updates. Follow the [trial and recovery rules](../EXTENSIONS.md#add-on-management).
- On a bad frame discard all its output, retain the previous valid frame with a host error indicator and suspend stale touch targets. Without a frame, show the stock fallback. Report add-on, revision, file, line, callback and reason, for example `main.lua:24 draw — canvas command limit exceeded`. Terminate a hung worker, cap restarts and disable repeat failures. A safe startup path must bypass every add-on.

## Implementation plan

The manifest, the capability check and the permission check of step 1 are in [api2](../extensions/air-package/src/api2.rs).

Steps 2 and 3 work on a Mac. [air-lua](../extensions/air-lua/src/lib.rs) runs Lua 5.4 through `mlua`, which compiles the bundled interpreter. Its [prelude](../extensions/air-lua/src/air.lua) holds the `air` module. The code declares an ordinary package, and each view replaces only the component tree of its screen, so the [panel](../panel/src/ui/package_screen.rs) needs no interpreter. `lair check` runs every screen with and without readings. A callback may take 2 million instructions and an add-on 16 MB.

Still open on the Mac: `age_s` of a reading, Rooms rebuilt in Lua and editor hints.

### Worker process

The simulator runs each program in a process of its own. [air-worker](../extensions/air-worker/src/lib.rs) is the side of the panel and knows nothing about Lua. The program that shows the display starts itself again as the worker, so there is no third binary.

- **One turn at a time.** The panel sends the readings, settings, screen and taps, and draws on. While the worker thinks, newer readings wait and only the last ones are sent. An answer brings the screens, actions and log messages.
- **Nothing is trusted.** The panel checks the declarations, component trees, drawings and requested actions of each answer again. A message has at most 8 MiB.
- **A callback that never ends.** The instruction limit stops ordinary loops. It cannot stop a single text search that runs for hours, so the worker ends itself after 3 seconds, 5 while loading, and names the line. The panel kills one that stays silent for another second.
- **A crash.** The last screens stay on the display and the worker starts again with fresh variables. After 3 failures within a minute it stays off until the next saved change. An add-on that never loaded is not tried again.
- **Closing.** A worker ends when its panel closes the connection, and by its own time limit if it hangs then.

`lair check` still runs the program in its own process. For a device, the memory of the whole process, its access to files and the network, a common limit for several add-ons and a sign on the display that an add-on is off are still open. Until then no firmware package may depend on `air-lua`.

Repeat the checks with `cargo test --locked --offline -p air-lua` and `cargo test --locked --offline -p local-air-preview program::`. The tests start real worker processes, hang and kill them. They also cover the gauge at zero, missing, stale and over-limit readings, one log line per crossing, a tap, a broken edit, line numbers of errors, endless loops, memory and drawing limits.

Each step has a demonstration or failure test. The authoring work can start on Mac while device recovery is developed separately. Device execution stays off until the isolation and recovery checks pass.

| Step | Work | Acceptance |
| --- | --- | --- |
| 1. Contract and fixtures | Define a separate API 2 schema, typed host messages and fixtures for the examples above. Keep [air-package](../extensions/air-package/src/lib.rs) independent of an interpreter. Compare candidate Lua runtimes for licensing, ARMv7 builds, cancellation, memory accounting and footprint | Parse both generations. Reject unknown API versions and missing capabilities before executing code. Capture unchanged API 1 Rooms snapshots |
| 2. Lua on Mac | Build a worker and SDK module with registration, snapshots, settings, quick tiles, native components, events and diagnostics. Add the template and watch mode | Start with the first example. Rebuild [Rooms](../sdk/examples/rooms) using all five editors and both tiles. Reload two revisions in one preview. Preserve settings. A broken edit reports a source line and leaves the prior view usable |
| 3. Inline Canvas | Add a canvas leaf and a checked command buffer to [add-on screens](../extensions/air-addon-ui/src/lib.rs). Replay through the existing painter. Pair hit regions with displayed frames | Run the gauge in both content areas, in both languages. Verify zero, missing, stale, threshold and over-range inputs, one log per crossing, a tap and a cancelled swipe. Reject oversized output |
| 4. Fullscreen and motion | Add reserved navigation, clock changes, animation scheduling and a saver prototype. Compare GPU and software output | Run the clock, then reproduce a small [Eyes](../panel/src/ui/savers/eyes.rs) animation. Confirm exit during a stalled callback, sleep, wake, fade, night mode and zero hidden animation callbacks |
| 5. Device qualification | Cross-build for ARMv7. Test isolated execution, candidate validation, offline disable, rollback and resource budgets on a test CGS1 | Inject infinite loops, memory exhaustion, worker death, invalid drawings, disk pressure and interrupted updates. A healthy add-on, stock UI, polling and history survive. Record [measurements](../panel/docs/COMPARE.md) for one and several add-ons against the stock baseline |
| 6. Integrations and SDK release | Bind HTTP JSON and Home Assistant read-only sources, add bounded history, finish diagnostics, packaging, editor hints and tutorials. Publish supported capabilities and limits | Swap the bedroom source without rewriting the view. Verify stale data and reconnection. A new author and an agent independently preview, install, update and roll back on one base build without firmware sources |

**First milestone.** Ship a Mac demonstration through step 3. The gauge must work from two files with native settings and a tap, with no device or network. Time the first edit with a new author. Keep advanced drawing, durable storage, notifications, background handlers and appliance control outside that milestone.

**Longer-term test.** Try recreating the stock clock, Eyes, weather and history screens with the public SDK. Record any private primitives they still need. Promote reusable ones only after measuring their cost and documenting a portable fallback.
