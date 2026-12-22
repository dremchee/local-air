---
title: Lua tutorial
description: Build a CGS1 add-on in Lua step by step, from the first text to settings, drawing, taps and a second screen.
---

[← Add-on SDK](../sdk.md)

# Write an add-on in Lua {#start}

This tutorial builds an add-on that shows CO₂ on a scale with a limit the owner can change. Every function is described in the [Lua reference](./lua-api.md).

::: warning Simulator only
A CGS1 does not run Lua add-ons yet. You can write, check and pack them, but `lair install` refuses to send them to the monitor.
:::

<div class="screens">

[![The finished add-on: CO₂ is above the limit](/screens/sdk-lua-main.png)](/screens/sdk-lua-main.png)
*The finished add-on: CO₂ is above the limit.*

[![A tap on the scale opens the second screen](/screens/sdk-lua-details.png)](/screens/sdk-lua-details.png)
*A tap on the scale opens the second screen.*

</div>

Create a project and leave the simulator open while you edit.

```sh
lair new my-scale --template lua --name "My scale"
lair dev my-scale
```

The template has two files. `manifest.json` names the program and lists what it needs. Give it access to all five sensors.

```json
{
  "id": "home.my_scale",
  "version": "0.1.0",
  "api": 2,
  "name": { "en": "My scale", "ru": "Моя шкала" },
  "entry": "main.lua",
  "requires": ["lua", "ui", "canvas"],
  "permissions": { "sensors": ["co2", "temperature", "humidity", "pm25", "tvoc"] }
}
```

`main.lua` is the program. The next steps replace the one from the template.

## 1. Show a text {#first-screen}

```lua
local air = require("air")
local ui = air.ui

air.screen("main", {
    title = { en = "CO2", ru = "CO2" },
    view = function(ctx)
        return ui.text({ en = "Hello", ru = "Привет" }, { style = "title" })
    end
})
```

`require("air")` loads the library, and `ui` is a short name for its components. `air.screen` adds a screen with the ID `main`. Its `view` function returns what the screen shows. Save the file, and the text appears in the simulator.

`view` is called again whenever a reading, a setting, the clock or the language changes. Each time, describe the whole screen for the current data. The simulator works out what to redraw.

## 2. Lay out readings {#layout}

A screen shows one component. To show several, put them into a column. The data arrives in `ctx`.

```lua
air.screen("main", {
    title = { en = "CO2", ru = "CO2" },
    view = function(ctx)
        local co2 = ctx.sensors.co2.value
        local message = { en = "The air is fresh", ru = "Воздух свежий" }
        if not co2 then
            message = { en = "No reading yet", ru = "Показаний пока нет" }
        elseif co2 >= 1000 then
            message = { en = "Air the room", ru = "Пора проветрить" }
        end
        return ui.column {
            gap = 28,
            ui.text(message, { style = "title" }),
            ui.reading("co2", { size = "large" })
        }
    end
})
```

`ui.reading` draws a reading like the home screen, so you do not format it yourself. `ctx.sensors.co2.value` is the number for your own logic. **It is `nil` while the sensor warms up or has no data**, so check it before you compare. Press 3 and then 0 in the simulator to take the CO₂ data away and see the third message.

For readings side by side use `ui.row`, and for a table use `ui.grid`.

## 3. Let the owner set the limit {#limit}

Declare a setting above the screen.

```lua
air.settings {
    limit = ui.number {
        label = { en = "CO2 limit", ru = "Порог CO2" },
        min = 600, max = 2000, step = 50, default = 1000, unit = "ppm"
    }
}
```

Then replace `1000` in `view` with the value of the setting.

```lua
elseif co2 >= ctx.settings.limit then
```

The page to change it is made for you under **Settings → Add-ons → My scale**. The message follows the new limit at once.

## 4. Draw a scale {#draw}

`ui.canvas` is a component you draw yourself. Give it a size and a function that receives the canvas `c`.

```lua
local function scale(c, ctx)
    local value = ctx.sensors.co2.value
    local limit = ctx.settings.limit
    -- Where a CO2 value lies on a scale from 0 to 2000 ppm.
    local function x(ppm)
        return math.min(1, ppm / 2000) * c.width
    end

    c:rect(0, 40, c.width, 24, { fill = "#343434", radius = 12 })
    if value then
        local color = value >= limit and "#FF825E" or "#58D68D"
        c:rect(0, 40, x(value), 24, { fill = color, radius = 12 })
    end
    c:line(x(limit), 28, x(limit), 76, { color = "#FFFFFF", width = 4 })
    c:text(x(limit), 100, string.format("%.0f", limit),
           { size = 28, align = "center", color = "#A1A6A8" })
end
```

Place the function above `air.screen` and add the canvas as the last item of the column.

```lua
ui.canvas { width = 660, height = 120, draw = scale }
```

The point 0, 0 is the top left corner of the canvas. x grows to the right and y grows downwards. Later commands paint over earlier ones: here the grey track comes first, then the coloured part, then the mark of the limit.

A screen in the home row is 660 pixels wide and 610 high. The column above needs 52 for the title, 300 for the large reading, 120 for the canvas and two gaps of 28, 528 in all.

## 5. React to a tap {#tap}

A tap needs a target. Add one at the end of `scale`. It covers the whole canvas and draws nothing.

```lua
c:hit("scale", 0, 0, c.width, c.height)
```

Then add a `tap` handler to the screen beside `view`, and a second screen for it to open.

```lua
tap = function(ctx, event)
    if event.id == "scale" then air.open("details") end
end
```

```lua
air.screen("details", {
    title = { en = "All readings", ru = "Все показания" },
    view = function(ctx)
        return ui.grid {
            columns = 2, gap = 30,
            ui.reading("temperature"), ui.reading("humidity"),
            ui.reading("pm25"), ui.reading("tvoc")
        }
    end
})
```

`event.id` tells which target was tapped, so one handler can serve several. The back button of the opened screen returns to the first one.

## The whole program {#program}

```lua
local air = require("air")
local ui = air.ui

air.settings {
    limit = ui.number {
        label = { en = "CO2 limit", ru = "Порог CO2" },
        min = 600, max = 2000, step = 50, default = 1000, unit = "ppm"
    }
}

local function scale(c, ctx)
    local value = ctx.sensors.co2.value
    local limit = ctx.settings.limit
    -- Where a CO2 value lies on a scale from 0 to 2000 ppm.
    local function x(ppm)
        return math.min(1, ppm / 2000) * c.width
    end

    c:rect(0, 40, c.width, 24, { fill = "#343434", radius = 12 })
    if value then
        local color = value >= limit and "#FF825E" or "#58D68D"
        c:rect(0, 40, x(value), 24, { fill = color, radius = 12 })
    end
    c:line(x(limit), 28, x(limit), 76, { color = "#FFFFFF", width = 4 })
    c:text(x(limit), 100, string.format("%.0f", limit),
           { size = 28, align = "center", color = "#A1A6A8" })
    c:hit("scale", 0, 0, c.width, c.height)
end

air.screen("main", {
    title = { en = "CO2", ru = "CO2" },
    view = function(ctx)
        local co2 = ctx.sensors.co2.value
        local message = { en = "The air is fresh", ru = "Воздух свежий" }
        if not co2 then
            message = { en = "No reading yet", ru = "Показаний пока нет" }
        elseif co2 >= ctx.settings.limit then
            message = { en = "Air the room", ru = "Пора проветрить" }
        end
        return ui.column {
            gap = 28,
            ui.text(message, { style = "title" }),
            ui.reading("co2", { size = "large" }),
            ui.canvas { width = 660, height = 120, draw = scale }
        }
    end,
    tap = function(ctx, event)
        if event.id == "scale" then air.open("details") end
    end
})

air.screen("details", {
    title = { en = "All readings", ru = "Все показания" },
    view = function(ctx)
        return ui.grid {
            columns = 2, gap = 30,
            ui.reading("temperature"), ui.reading("humidity"),
            ui.reading("pm25"), ui.reading("tvoc")
        }
    end
})
```

Run `lair check my-scale`. It runs every screen with sample readings and then without any, so it finds a forgotten check for missing data.

## Remember earlier readings {#state}

A variable outside the functions keeps its value between calls. This program collects CO₂ readings while its screen is open and draws them as a line. A tap clears it.

<div class="screens">

[![A chart of the CO₂ readings collected while the screen was open](/screens/sdk-lua-chart.png)](/screens/sdk-lua-chart.png)
*A chart of the CO₂ readings collected while the screen was open.*

</div>

```lua
local air = require("air")
local ui = air.ui
local samples = {}

air.on("sensor.co2", function(ctx, event)
    local value = event.current.value
    if value then
        samples[#samples + 1] = value
        if #samples > 30 then table.remove(samples, 1) end
    end
end)

local function chart(c, ctx)
    c:rect(0, 0, c.width, c.height, { fill = "#1D2022", radius = 16 })
    local function point(index)
        local part = math.min(1, samples[index] / 2000)
        return (index - 1) * c.width / 29, c.height * (1 - part)
    end
    for index = 2, #samples do
        local x1, y1 = point(index - 1)
        local x2, y2 = point(index)
        c:line(x1, y1, x2, y2, { color = "#58D68D", width = 4 })
    end
    c:hit("chart", 0, 0, c.width, c.height)
end

air.screen("main", {
    view = function(ctx)
        return ui.column {
            ui.reading("co2", { size = "large" }),
            ui.canvas { width = 660, height = 240, draw = chart }
        }
    end,
    tap = function(ctx, event)
        if event.id == "chart" then samples = {} end
    end
})
```

Such variables start over when the add-on is loaded again, and an add-on cannot store data of its own yet. For the recorded history, open the stock chart with [`air.openHistory`](./lua-api.md#navigation).
