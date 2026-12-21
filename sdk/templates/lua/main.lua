local air = require("air")
local ui = air.ui

-- Lives until the add-on is loaded again.
local show_limit = false

-- The owner changes it under Settings > Add-ons.
air.settings {
    limit = ui.number {
        label = { en = "CO2 limit", ru = "Порог CO2" },
        min = 600, max = 2000, step = 50, default = 1000, unit = "ppm"
    }
}

-- Angles are degrees clockwise from the right, lengths are pixels.
local function gauge(c, ctx)
    local value = ctx.sensors.co2.value
    local limit = ctx.settings.limit
    local x, y = c.width / 2, c.height / 2 + 20
    c:arc(x, y, 130, 135, 270, { color = "#343434", width = 14 })
    -- Without a current reading there is no value. It never becomes zero.
    if value then
        local part = math.min(1, math.max(0, value / 2000))
        local color = value >= limit and "#FF825E" or "#58D68D"
        c:arc(x, y, 130, 135, 270 * part, { color = color, width = 14 })
    end
    local number = show_limit and limit or value
    c:text(x, y, number and string.format("%.0f", number) or "--",
           { size = 72, align = "center" })
    local label = show_limit and { en = "Limit, ppm", ru = "Порог, ppm" } or "ppm"
    c:text(x, y + 66, label, { size = 26, align = "center", color = "#A1A6A8" })
    c:hit("gauge", x - 130, y - 130, 260, 260)
end

air.screen("main", {
    view = function(ctx)
        local co2 = ctx.sensors.co2.value
        local rows = { ui.canvas { width = 660, height = 320, draw = gauge } }
        if co2 and co2 >= ctx.settings.limit then
            rows[#rows + 1] = ui.text({ en = "Air the room", ru = "Пора проветрить" }, { center = true })
        end
        rows[#rows + 1] = ui.row { ui.reading("temperature"), ui.reading("humidity") }
        return ui.column(rows)
    end,
    tap = function(ctx, event)
        if event.id == "gauge" then show_limit = not show_limit end
    end
})

air.on("sensor.co2", function(ctx, event)
    local before = event.previous and event.previous.value
    local now = event.current.value
    local limit = ctx.settings.limit
    if before and now and before < limit and now >= limit then
        air.log("CO2 crossed the limit")
    end
end)
