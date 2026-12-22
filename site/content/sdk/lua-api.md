---
title: Lua reference
description: Every function of the air library for CGS1 add-ons, with its options, data, events, drawing commands and limits.
---

[← Add-on SDK](../sdk.md)

# Lua reference {#library}

An add-on is written in Lua 5.4 and loads one library.

```lua
local air = require("air")
local ui = air.ui
```

New to it? Start with the [tutorial](./lua.md). Lua add-ons run only in the simulator for now.

| Function | Where it works | What it does |
| --- | --- | --- |
| [`air.screen`](#screen) | While the file loads | Adds a screen |
| [`air.settings`](#lua-settings) | While the file loads | Adds settings |
| [`air.quick`](#lua-quick) | While the file loads | Adds a quick control button |
| [`air.on`](#on) | While the file loads | Runs a function when a value changes |
| [`air.open`, `air.back`, `air.openHistory`](#navigation) | In handlers | Opens a page |
| [`air.log`, `air.invalidate`](#other) | Everywhere | Writes to the log, asks for a redraw |

## Manifest {#lua-manifest}

| Field | Value |
| --- | --- |
| `id`, `version`, `name`, `icon` | As in a [JSON add-on](./json.md#manifest) |
| `api` | `2` for Lua |
| `entry` | The program, such as `main.lua` |
| `requires` | `"lua"` always, `"ui"` for components, `"canvas"` for drawing, `"history.open"` for the stock chart |
| `permissions.sensors` | Sensors you read: `co2`, `pm25`, `tvoc`, `temperature`, `humidity` |
| `permissions.actions` | `["history.open"]` if you open the stock chart |

Screens, settings and buttons are declared in the program and have no fields here. Reading a sensor that is not listed is an error.

## Order of calls {#order}

1. `main.lua` runs once when the add-on loads. It declares everything, and there are no readings yet.
2. When a screen appears, its `show` runs, then the `air.on` handlers get every current value.
3. When something changes or a target is tapped, the matching handler runs.
4. Then `view` builds the screens again. It can also run for a screen that is not on the display.

Do not count on how often `view` runs, and keep changes of your variables in handlers.

## air.screen {#screen}

```lua
air.screen("main", {
    title = { en = "Air", ru = "Воздух" },
    view = function(ctx) return ui.reading("co2") end,
    tap = function(ctx, event) end,
    show = function(ctx) end,
    hide = function(ctx) end
})
```

| Field | Meaning |
| --- | --- |
| `title` | Heading when the screen is opened from a button or settings. The name of the add-on if omitted |
| `view(ctx)` | Required. Returns one component |
| `tap(ctx, event)` | A target from `c:hit` was tapped. `event.id` is its name, `event.x` and `event.y` the point on the canvas |
| `show(ctx)`, `hide(ctx)` | The screen appeared or went away |

An add-on needs at least one screen and can have up to 8. They follow the order in the file.

## The ctx data {#ctx}

| Field | Contents |
| --- | --- |
| `ctx.sensors.co2.status` | `"ok"`, `"warming"`, `"missing"` or `"stale"` |
| `ctx.sensors.co2.value` | A number, only while the status is `ok`. Otherwise `nil` |
| `ctx.sensors.co2.unit` | Unit of the value, such as `ppm` |
| `ctx.settings.limit` | Value of the setting `limit` |
| `ctx.locale` | `"ru"` for the Russian interface, `"en"` for any other |
| `ctx.clock.valid` | Whether the clock is set |
| `ctx.clock.time`, `ctx.clock.date` | Text in the owner's format, only while the clock is set |

`ctx` cannot be changed. A toggle setting is `true` or `false`, a choice is the ID of the option, a number is a number, and a time is text such as `"07:30"`.

## Texts and colours {#values}

A text is a string, a number or a table with both languages: `{ en = "Air", ru = "Воздух" }`. A plain string is shown in every language. The fonts of the monitor do not have every character, so write `CO2` without the subscript.

A colour is `"#RRGGBB"` or, with transparency, `"#RRGGBBAA"`.

## Components {#components}

Only `view` needs components. Children and options share one table.

```lua
ui.row { gap = 10, align = "center", ui.icon("leaf.svg"), ui.text("Fresh") }
```

| Component | Options | Size on the screen |
| --- | --- | --- |
| `ui.column { ... }` | `gap` 0–60, 20 if omitted, `justify`, `align` | Children from top to bottom |
| `ui.row { ... }` | The same | Children from left to right |
| `ui.grid { ... }` | `columns` 1–4, `gap` | Equal columns |
| `ui.text(text, { ... })` | `style`, `muted`, `center` | Wraps to the width |
| `ui.reading(key, { ... })` | `size = "small"` or `"large"` | 315 × 104 or 660 × 300 |
| `ui.icon(file, { ... })` | `size` 16–240, 48 if omitted | A square |
| `ui.canvas { ... }` | `width`, `height`, `draw` | Its own size, or smaller if the place is narrow |

- `justify` places children along the row or column: `"start"`, `"center"`, `"end"`, `"space_between"`. `align` places them across it: `"start"`, `"center"`, `"end"`, `"stretch"`.
- `style` of a text is `"title"`, `"label"`, `"body"` or `"note"`, from large to small. `muted = true` makes it grey and `center = true` centres it.
- `size` in pixels sets the length of a column, row, grid, text or canvas along its parent. For a reading and an icon, `size` has the meaning in the table.
- `fill` with a weight of up to 10 gives any component a share of the free space, such as `ui.column { fill = 1, ... }`.

A child that is `nil` or `false` is left out, which makes conditions short.

```lua
local co2 = ctx.sensors.co2.value
return ui.column {
    ui.reading("co2", { size = "large" }),
    co2 and co2 > 1000 and ui.text({ en = "Air the room", ru = "Пора проветрить" })
}
```

In the home row a screen has 660 × 610 pixels. Opened from a button or the settings, it has 660 × 570 below its title.

## Canvas commands {#canvas}

`ui.canvas { width = 660, height = 240, draw = chart }` calls `chart(c, ctx)`. Draw with the methods of `c`. Lengths are in pixels from the top left corner, and anything outside the canvas is cut off.

| Method | Draws |
| --- | --- |
| `c:clear(color)` | The whole canvas, black if you name no colour |
| `c:line(x1, y1, x2, y2, pen)` | A line |
| `c:arc(x, y, r, start, sweep, pen)` | An arc of radius `r` around `x, y` |
| `c:rect(x, y, w, h, style)` | A rectangle from its top left corner |
| `c:circle(x, y, r, style)` | A circle around `x, y` |
| `c:text(x, y, text, options)` | One line of text |
| `c:icon(file, x, y, size)` | An SVG from its top left corner, `size` 16–240 |
| `c:hit(id, x, y, w, h)` | Nothing. The rectangle becomes a target for `tap` |

`c.width` and `c.height` are the size of the canvas.

**Pen** for lines and arcs: `{ color = "#FFFFFF", width = 2 }`. These are the values if you omit it.

**Style** for shapes: `fill` is the colour inside, `pen` the outline and `radius` the rounding of a rectangle. Use one or both of the first two. Without a style a shape is white.

```lua
c:rect(0, 0, 200, 80, { fill = "#1D2022", pen = { color = "#58D68D", width = 3 }, radius = 16 })
```

**Text options**: `size` 8–400, 28 if omitted, `align` `"left"`, `"center"` or `"right"`, and `color`. `x` is the left edge, middle or right edge, depending on `align`. `y` is the middle of the line.

**Angles** are degrees clockwise. 0 points right, 90 down. A gauge open at the bottom starts at 135 and turns by 270.

```lua
c:arc(330, 160, 130, 135, 270, { color = "#343434", width = 14 })
c:arc(330, 160, 130, 135, 270 * part, { color = "#58D68D", width = 14 })
```

**Targets** need different IDs within one screen. If they overlap, the last one gets the tap.

## air.settings {#lua-settings}

Takes a table of settings by their IDs. The settings page is made from it.

```lua
air.settings {
    large = ui.toggle { label = { en = "Large digits", ru = "Крупные цифры" }, default = false, order = 1 },
    main = ui.choice {
        label = { en = "Main reading", ru = "Главный показатель" },
        options = {
            { id = "co2", label = "CO2" },
            { id = "humidity", label = { en = "Humidity", ru = "Влажность" } }
        },
        default = "co2", order = 2
    },
    limit = ui.number { label = { en = "CO2 limit", ru = "Порог CO2" }, min = 600, max = 2000, step = 50, default = 1000, unit = "ppm", order = 3 },
    airing = ui.time { label = { en = "Airing", ru = "Проветривание" }, default = "07:30", order = 4 },
    room = ui.textInput { label = { en = "Room", ru = "Комната" }, max = 24, default = "Office", order = 5 }
}
```

`order` sets the place on the page. Without it, settings are sorted by ID. The limits are those of [JSON settings](./json.md#settings). A program can read settings but not change them.

## air.quick {#lua-quick}

```lua
air.quick("open", { kind = "open", screen = "main", icon = "icon.svg" })
air.quick("large", { kind = "toggle", setting = "large", icon = "large.svg" })
```

`open` opens a screen of the add-on, `toggle` switches a toggle setting. The icon is an SVG file in the project, drawn as described for [JSON add-ons](./json.md#quick).

## air.on {#on}

```lua
air.on("sensor.co2", function(ctx, event)
    local before = event.previous and event.previous.value
    local now = event.current.value
    if before and now and before < 1000 and now >= 1000 then
        air.log("CO2 crossed 1000 ppm")
    end
end)

air.on("setting.limit", function(ctx, event)
    air.log("New limit", event.current)
end)
```

The name is `sensor.` with a sensor or `setting.` with the ID of a setting. Handlers run only while a screen of the add-on is on the display.

`event.current` is the new value and `event.previous` the old one. For a sensor each is a table with `status`, `unit` and `value`. When a screen appears, every handler gets the current value without a previous one.

## Navigation {#navigation}

| Function | What it does |
| --- | --- |
| `air.open("details")` | Opens a screen of this add-on |
| `air.back()` | Returns to the previous page |
| `air.openHistory("co2", "24h")` | Opens the stock chart of a sensor for `"24h"` or `"30d"` |

They work in `tap`, `show`, `hide` and `air.on` handlers. For the chart, the manifest needs `"history.open"` both in `requires` and in `permissions.actions`, and the sensor in `permissions.sensors`.

## Log and redraw {#other}

`air.log(...)` writes its values to **Logs** in the simulator and to the terminal, with the line it was called from. `print(...)` does the same.

`air.invalidate()` asks for `view` to run again. You rarely need it, because this already happens after every handler and every change of data.

## Limits {#lua-limits}

| What | Limit |
| --- | --- |
| Program | One file, 64 KiB. `require` loads only `"air"` |
| Memory | 16 MiB |
| One call | About 2 million Lua instructions, then it stops with an error. The simulator also ends an add-on that has not answered for 3 seconds and starts it again. After 3 failures within a minute it stays off until you save a file |
| Screen | 48 components in up to 6 levels |
| Canvas | 720 × 720 pixels, 1,024 commands, 32 targets |
| Log | 20 messages of 200 characters from one call |

The standard `math`, `string`, `table` and `utf8` libraries are available. There is no `io`, `os` or `load`, and no access to files or the network. Timers, animation, stored data and fullscreen drawing are not available yet.
