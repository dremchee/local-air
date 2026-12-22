-- The `air` module and the callbacks of an add-on. The host runs this file
-- first and keeps the table it returns. The add-on gets `air` alone.
--
-- `host.fail` raises an error at the line of the add-on that called in.
local host = ...
local entry, air, ui = {}, {}, {}
-- What the add-on may do now: "register", "handler" or "view".
local phase = "register"

local fail = host.fail

-- A copied function keeps working when the add-on changes a library.
local floor, huge, kind_of, match = math.floor, math.huge, math.type, string.match

local function finite(value)
    return kind_of(value) and value == value and value ~= huge and value ~= -huge
end

local function id_like(value)
    return type(value) == "string" and #value <= 32 and match(value, "^[a-z][a-z0-9_]*$")
end

-- `value` for both languages, or nothing when it is not a text.
local function text(value)
    if type(value) == "number" then
        value = tostring(value)
    end
    if type(value) == "string" then
        return { en = value, ru = value }
    end
    if type(value) == "table" and type(value.en) == "string" and type(value.ru) == "string" then
        return { en = value.en, ru = value.ru }
    end
end

local TEXT = "a text is expected: a string, a number or { en = ..., ru = ... }"

local function unknown(options, known)
    for key in pairs(options) do
        if type(key) == "string" and not known[key] then
            return "unknown option " .. key
        end
    end
end

local function set(...)
    local keys = {}
    for _, key in ipairs({ ... }) do
        keys[key] = true
    end
    return keys
end

-- Components ---------------------------------------------------------------

local LAYOUT = { size = true, fill = true }

-- A node of the screen tree in the form of a screen file.
local function node(kind, spec, options)
    local made = { [kind] = spec, ["@line"] = host.line(), fill = options.fill }
    if kind_of(options.size) then
        made.size = options.size
    end
    return made
end

local function container(kind, ...)
    local names = set("size", "fill", "gap", ...)
    return function(options)
        if type(options) ~= "table" then
            fail("ui." .. kind .. " takes a table of components")
        end
        local wrong = unknown(options, names)
        if wrong then
            fail(wrong)
        end
        local last = 0
        for key in pairs(options) do
            if kind_of(key) == "integer" and key > last then
                last = key
            end
        end
        if last > 1000 then
            fail("too many components")
        end
        local children = {}
        for index = 1, last do
            local child = options[index]
            -- `warm and ui.text(...)` leaves nothing when it is not warm.
            if child then
                if type(child) ~= "table" or not child["@line"] then
                    fail("item " .. index .. " is not a component")
                end
                children[#children + 1] = child
            end
        end
        local spec = { children = children }
        for name in pairs(names) do
            if not LAYOUT[name] then
                spec[name] = options[name]
            end
        end
        return (node(kind, spec, options))
    end
end

ui.column = container("column", "justify", "align")
ui.row = container("row", "justify", "align")
ui.grid = container("grid", "columns")

local TEXT_OPTIONS = set("en", "ru", "style", "muted", "center", "size", "fill")

function ui.text(value, options)
    options = options or (type(value) == "table" and value) or {}
    local shown = text(value)
    if not shown then
        fail(TEXT)
    end
    local wrong = unknown(options, TEXT_OPTIONS)
    if wrong then
        fail(wrong)
    end
    return (node("text", {
        value = shown,
        style = options.style,
        muted = options.muted,
        center = options.center,
    }, options))
end

local READING_OPTIONS = set("size", "fill")

function ui.reading(key, options)
    options = options or {}
    if not host.sensors[key] then
        fail(tostring(key) .. " is not in permissions.sensors of manifest.json")
    end
    local wrong = unknown(options, READING_OPTIONS)
    if wrong then
        fail(wrong)
    end
    local size = type(options.size) == "string" and options.size or nil
    return (node("reading", { key = key, size = size }, options))
end

local ICON_OPTIONS = set("size", "fill")

function ui.icon(file, options)
    options = options or {}
    local wrong = unknown(options, ICON_OPTIONS)
    if wrong then
        fail(wrong)
    end
    return (node("icon", { file = file, size = options.size }, { fill = options.fill }))
end

local CANVAS_OPTIONS = set("width", "height", "draw", "size", "fill")

function ui.canvas(options)
    if type(options) ~= "table" then
        fail("ui.canvas takes a table with width, height and draw")
    end
    local wrong = unknown(options, CANVAS_OPTIONS)
    if wrong then
        fail(wrong)
    end
    if not host.has.canvas then
        fail('add "canvas" to requires of manifest.json')
    end
    for _, side in ipairs({ "width", "height" }) do
        local value = options[side]
        if not finite(value) or value <= 0 or value > host.max_side then
            fail(side .. " must be a number above 0, at most " .. host.max_side)
        end
    end
    if type(options.draw) ~= "function" then
        fail("draw must be a function")
    end
    local made = node("canvas", 0, options)
    made["@draw"] = options
    return made
end

-- Drawing ------------------------------------------------------------------

local function color(value, default)
    if value == nil then
        value = default
    end
    if type(value) == "string" and (match(value, "^#%x%x%x%x%x%x$") or match(value, "^#%x%x%x%x%x%x%x%x$")) then
        return value
    end
end

local COLOR = "a color is #RRGGBB or #RRGGBBAA"

local PEN_OPTIONS = set("color", "width")

-- A pen, or a message about what is wrong with it.
local function pen(options)
    options = options or {}
    if type(options) ~= "table" then
        return nil, "a pen is { color = ..., width = ... }"
    end
    local wrong = unknown(options, PEN_OPTIONS)
    if wrong then
        return nil, wrong
    end
    local made = { color = color(options.color, "#FFFFFF"), width = options.width or 2 }
    if not made.color then
        return nil, COLOR
    end
    if not finite(made.width) or made.width <= 0 or made.width > 720 then
        return nil, "the width of a pen must be above 0"
    end
    return made
end

local STYLE_OPTIONS = set("fill", "pen", "radius")

local function style(options)
    options = options or { fill = "#FFFFFF" }
    if type(options) ~= "table" then
        return nil, "a style is { fill = ..., pen = ... }"
    end
    local wrong = unknown(options, STYLE_OPTIONS)
    if wrong then
        return nil, wrong
    end
    local made = {}
    if options.fill ~= nil then
        made.fill = color(options.fill)
        if not made.fill then
            return nil, COLOR
        end
    end
    if options.pen ~= nil then
        made.pen, wrong = pen(options.pen)
        if wrong then
            return nil, wrong
        end
    end
    return made
end

-- What is wrong with the numbers of a command.
local function numbers(names, ...)
    for index, name in ipairs(names) do
        local value = select(index, ...)
        if not finite(value) or value > 10000 or value < -10000 then
            return name .. " must be a number"
        end
    end
end

local draw = {}
local commands, hits, targets

local function add(command)
    if not commands then
        return "a canvas can be drawn only inside draw"
    end
    if #commands >= host.max_commands then
        return "at most " .. host.max_commands .. " drawing commands"
    end
    command["@line"] = host.line()
    commands[#commands + 1] = command
end

function draw:clear(fill)
    fill = color(fill, "#000000")
    local wrong = not fill and COLOR or add({ "clear", color = fill })
    if wrong then
        fail(wrong)
    end
end

function draw:line(x1, y1, x2, y2, options)
    local wrong = numbers({ "x1", "y1", "x2", "y2" }, x1, y1, x2, y2)
    local made, bad = pen(options)
    wrong = wrong or bad or add({ "line", x1, y1, x2, y2, pen = made })
    if wrong then
        fail(wrong)
    end
end

function draw:arc(x, y, r, start, sweep, options)
    local wrong = numbers({ "x", "y", "r", "start", "sweep" }, x, y, r, start, sweep)
    if not wrong and r < 0 then
        wrong = "r must not be negative"
    end
    local made, bad = pen(options)
    wrong = wrong or bad or add({ "arc", x, y, r, start, sweep, pen = made })
    if wrong then
        fail(wrong)
    end
end

function draw:rect(x, y, w, h, options)
    local wrong = numbers({ "x", "y", "w", "h" }, x, y, w, h)
    local made, bad = style(options)
    wrong = wrong or bad
    if not wrong and (w < 0 or h < 0) then
        wrong = "w and h must not be negative"
    end
    local radius = options and options.radius or 0
    if not wrong and (not finite(radius) or radius < 0 or radius > 360) then
        wrong = "radius must be 0 to 360"
    end
    wrong = wrong or add({ "rect", x, y, w, h, radius, fill = made.fill, pen = made.pen })
    if wrong then
        fail(wrong)
    end
end

function draw:circle(x, y, r, options)
    local wrong = numbers({ "x", "y", "r" }, x, y, r)
    if not wrong and r < 0 then
        wrong = "r must not be negative"
    end
    local made, bad = style(options)
    wrong = wrong or bad or add({ "circle", x, y, r, fill = made.fill, pen = made.pen })
    if wrong then
        fail(wrong)
    end
end

local DRAWN_TEXT_OPTIONS = set("size", "align", "color")
local ALIGN = set("left", "center", "right")

function draw:text(x, y, value, options)
    options = options or {}
    local wrong = numbers({ "x", "y" }, x, y)
    local shown = text(value)
    local size, align = options.size or 28, options.align or "left"
    local ink = color(options.color, "#FFFFFF")
    if not shown then
        wrong = wrong or TEXT
    elseif #shown.en > 256 or #shown.ru > 256 or match(shown.en .. shown.ru, "%c") then
        wrong = wrong or "a text is one line of at most 256 bytes"
    end
    wrong = wrong or unknown(options, DRAWN_TEXT_OPTIONS)
    if not finite(size) or size < 8 or size > 400 then
        wrong = wrong or "size must be 8 to 400"
    end
    if not ALIGN[align] then
        wrong = wrong or "align is left, center or right"
    end
    wrong = wrong or not ink and COLOR
    wrong = wrong or add({ "text", x, y, size, text = shown, align = align, color = ink })
    if wrong then
        fail(wrong)
    end
end

function draw:icon(file, x, y, size)
    size = size or 48
    local wrong = numbers({ "x", "y" }, x, y)
    if type(file) ~= "string" or not match(file, "%.svg$") then
        wrong = wrong or "an icon is an SVG file of the add-on"
    end
    if not finite(size) or size < 16 or size > 240 then
        wrong = wrong or "size must be 16 to 240"
    end
    wrong = wrong or add({ "icon", x, y, size, file = file })
    if wrong then
        fail(wrong)
    end
end

function draw:hit(id, x, y, w, h)
    local wrong = numbers({ "x", "y", "w", "h" }, x, y, w, h)
    if not id_like(id) then
        wrong = wrong or "a target id is lowercase letters, digits and _"
    elseif not hits then
        wrong = wrong or "a canvas can be drawn only inside draw"
    elseif targets[id] then
        wrong = wrong or "this screen already has a target " .. id
    elseif #hits >= host.max_hits then
        wrong = wrong or "at most " .. host.max_hits .. " targets on one canvas"
    end
    if wrong then
        fail(wrong)
    end
    targets[id] = true
    hits[#hits + 1] = { x, y, w, h, id = id }
end

local function canvas(width, height)
    return setmetatable({}, {
        __index = function(_, key)
            if key == "width" then
                return width
            elseif key == "height" then
                return height
            elseif draw[key] then
                return draw[key]
            end
            fail("a canvas has no " .. tostring(key))
        end,
        __newindex = function()
            fail("a canvas has no fields to set")
        end,
        __metatable = false,
    })
end

-- Declarations -------------------------------------------------------------

local screens, order, settings, quick, handlers = {}, {}, {}, {}, {}

local function declare(name)
    if phase ~= "register" then
        fail("air." .. name .. " works only while main.lua loads")
    end
end

local SETTINGS = {
    toggle = set("label", "default", "order"),
    choice = set("label", "default", "order", "options"),
    number = set("label", "default", "order", "min", "max", "step", "unit"),
    time = set("label", "default", "order"),
    textInput = set("label", "default", "order", "max"),
}

for kind, names in pairs(SETTINGS) do
    ui[kind] = function(options)
        if type(options) ~= "table" then
            fail("ui." .. kind .. " takes a table")
        end
        local wrong = unknown(options, names)
        if wrong then
            fail(wrong)
        end
        local made = { type = kind == "textInput" and "text" or kind, ["@line"] = host.line() }
        for name in pairs(names) do
            made[name] = options[name]
        end
        made.label = text(options.label)
        if not made.label then
            fail("label: " .. TEXT)
        end
        if kind == "choice" and type(options.options) == "table" then
            made.options = {}
            for index, option in ipairs(options.options) do
                local label = type(option) == "table" and text(option.label)
                if not label then
                    fail("option " .. index .. " is { id = ..., label = ... }")
                end
                made.options[index] = { id = option.id, label = label }
            end
        end
        if options.order ~= nil and not finite(options.order) then
            fail("order must be a number")
        end
        return made
    end
end

function air.settings(items)
    declare("settings")
    if type(items) ~= "table" then
        fail("air.settings takes a table of settings")
    end
    for id, item in pairs(items) do
        if not id_like(id) then
            fail("a setting id is lowercase letters, digits and _")
        elseif settings[id] then
            fail("setting " .. id .. " is declared twice")
        elseif type(item) ~= "table" or not item["@line"] or not item.type then
            fail("setting " .. id .. " is not made by ui.toggle, ui.choice, ui.number, ui.time or ui.textInput")
        end
        item.id = id
        settings[id] = item
    end
end

local SCREEN = set("title", "view", "tap", "show", "hide")

function air.screen(id, spec)
    declare("screen")
    if not id_like(id) then
        fail("a screen id is lowercase letters, digits and _")
    elseif screens[id] then
        fail("screen " .. id .. " is declared twice")
    elseif type(spec) ~= "table" then
        fail("air.screen takes an id and a table")
    end
    local wrong = unknown(spec, SCREEN)
    if wrong then
        fail(wrong)
    end
    for _, name in ipairs({ "view", "tap", "show", "hide" }) do
        if type(spec[name]) ~= "function" and (name == "view" or spec[name] ~= nil) then
            fail(name .. " must be a function")
        end
    end
    local title = spec.title ~= nil and text(spec.title)
    if spec.title ~= nil and not title then
        fail("title: " .. TEXT)
    end
    screens[id] = { title = title, view = spec.view, tap = spec.tap, show = spec.show, hide = spec.hide }
    order[#order + 1] = id
end

local QUICK = set("kind", "screen", "setting", "icon")

function air.quick(id, spec)
    declare("quick")
    if not id_like(id) then
        fail("a tile id is lowercase letters, digits and _")
    elseif type(spec) ~= "table" then
        fail("air.quick takes an id and a table")
    end
    local wrong = unknown(spec, QUICK)
    if wrong then
        fail(wrong)
    end
    for _, tile in ipairs(quick) do
        if tile.id == id then
            fail("tile " .. id .. " is declared twice")
        end
    end
    if spec.kind ~= "open" and spec.kind ~= "toggle" then
        fail("kind is open or toggle")
    end
    if type(spec.icon) ~= "string" or not match(spec.icon, "%.svg$") then
        fail("icon is an SVG file of the add-on")
    end
    local tile = { id = id, kind = spec.kind, icon = spec.icon, ["@line"] = host.line() }
    tile.target = spec.kind == "open" and spec.screen or spec.kind == "toggle" and spec.setting
    if type(tile.target) ~= "string" then
        fail("a tile of kind open names a screen, a tile of kind toggle names a setting")
    end
    quick[#quick + 1] = tile
end

function air.on(event, handler)
    declare("on")
    local source, id = match(tostring(event), "^(%a+)%.([a-z0-9_]+)$")
    if source == "sensor" and not host.sensors[id] then
        fail(id .. " is not in permissions.sensors of manifest.json")
    elseif source ~= "sensor" and source ~= "setting" then
        fail("an event is sensor.co2 or setting.id")
    elseif type(handler) ~= "function" then
        fail("the handler must be a function")
    end
    handlers[#handlers + 1] = { event = event, setting = source == "setting" and id, run = handler, line = host.line() }
end

-- Actions ------------------------------------------------------------------

local actions = {}

local function act(name, action)
    if phase ~= "handler" then
        fail("air." .. name .. " works only in tap, show, hide and air.on handlers")
    elseif #actions >= 8 then
        fail("too many actions at once")
    end
    actions[#actions + 1] = action
end

function air.open(id)
    if not screens[id] then
        fail("there is no screen " .. tostring(id))
    end
    act("open", { "open", id })
end

function air.back()
    act("back", { "back" })
end

function air.openHistory(key, period)
    if not host.has["history.open"] then
        fail('add "history.open" to requires of manifest.json')
    elseif not host.sensors[key] then
        fail(tostring(key) .. " is not in permissions.sensors of manifest.json")
    elseif period ~= "24h" and period ~= "30d" then
        fail('the period is "24h" or "30d"')
    end
    act("openHistory", { "history", key, period })
end

function air.invalidate()
    -- A view that asks for the next view would never rest.
    if phase ~= "view" then
        entry.dirty = true
    end
end

function air.log(...)
    local parts = {}
    for index = 1, select("#", ...) do
        parts[index] = tostring((select(index, ...)))
    end
    host.log(table.concat(parts, " "))
end

air.ui = ui

-- Callbacks ----------------------------------------------------------------

local ctx

local function frozen(values, missing)
    return setmetatable({}, {
        __index = function(_, key)
            local value = values[key]
            local message = value == nil and missing and missing(key)
            if message then
                fail(message)
            end
            return value
        end,
        __newindex = function()
            fail("ctx cannot be changed")
        end,
        __pairs = function()
            return function(_, key)
                return next(values, key)
            end
        end,
        __metatable = false,
    })
end

-- Take new readings, settings, language and time.
function entry.update(raw)
    local sensors = {}
    for key, reading in pairs(raw.sensors) do
        sensors[key] = frozen(reading)
    end
    ctx = frozen({
        sensors = frozen(sensors, function(key)
            return tostring(key) .. " is not in permissions.sensors of manifest.json"
        end),
        settings = frozen(raw.settings, function(key)
            return "there is no setting " .. tostring(key)
        end),
        locale = raw.locale,
        clock = frozen(raw.clock),
    })
end

-- What the add-on declared, in the order it is shown. The host checks it.
function entry.declared()
    for _, handler in ipairs(handlers) do
        if handler.setting and not settings[handler.setting] then
            host.at(handler.line, "there is no setting " .. handler.setting)
        end
    end
    for _, tile in ipairs(quick) do
        local setting = settings[tile.target]
        if tile.kind == "open" and not screens[tile.target] then
            host.at(tile["@line"], "there is no screen " .. tile.target)
        elseif tile.kind == "toggle" and not (setting and setting.type == "toggle") then
            host.at(tile["@line"], "there is no toggle setting " .. tile.target)
        end
    end
    local items = {}
    for _, item in pairs(settings) do
        items[#items + 1] = item
    end
    table.sort(items, function(a, b)
        local first, second = a.order or huge, b.order or huge
        if first ~= second then
            return first < second
        end
        return a.id < b.id
    end)
    for _, item in ipairs(items) do
        item.order = nil
    end
    local shown = {}
    for index, id in ipairs(order) do
        shown[index] = { id = id, title = screens[id].title or nil }
    end
    return { settings = items, screens = shown, quick = quick }
end

local function handle(run, ...)
    phase, actions = "handler", {}
    run(...)
    entry.dirty = true
    return actions
end

-- Run a handler of a screen: show, hide or tap.
function entry.screen(id, name, event)
    phase = "handler"
    local run = screens[id][name]
    return run and handle(run, ctx, event) or {}
end

-- Run the handlers of `sensor.co2` or `setting.limit`.
function entry.event(event, previous, current)
    local asked = {}
    for _, handler in ipairs(handlers) do
        if handler.event == event then
            for _, action in ipairs(handle(handler.run, ctx, { previous = previous, current = current })) do
                asked[#asked + 1] = action
            end
        end
    end
    return asked
end

-- Build a screen: its tree and the drawings that the tree names by number.
function entry.view(id)
    phase, targets = "view", {}
    entry.dirty = false
    local drawings = {}
    host.callback("view")
    local tree = screens[id].view(ctx)
    if type(tree) ~= "table" or not tree["@line"] then
        error("view of " .. id .. " must return a component", 0)
    end
    local function copy(made, depth)
        if depth > 16 then
            error("too many components inside each other", 0)
        end
        local result = {}
        for key, value in pairs(made) do
            result[key] = value
        end
        local options = made["@draw"]
        if options then
            result["@draw"] = nil
            commands, hits = {}, {}
            host.callback("draw")
            options.draw(canvas(options.width, options.height), ctx)
            drawings[#drawings + 1] =
                { width = options.width, height = options.height, commands = commands, hits = hits }
            commands, hits = nil, nil
            result.canvas = #drawings - 1
        end
        for _, kind in ipairs({ "column", "row", "grid" }) do
            local spec = made[kind]
            if spec then
                local children = {}
                for index, child in ipairs(spec.children) do
                    children[index] = copy(child, depth + 1)
                end
                result[kind] = {}
                for key, value in pairs(spec) do
                    result[kind][key] = value
                end
                result[kind].children = children
            end
        end
        return result
    end
    return copy(tree, 0), drawings
end

-- After an error the next callback starts clean.
function entry.reset()
    commands, hits, actions = nil, nil, {}
end

-- The language ---------------------------------------------------------------

-- A caught error must not hide that the add-on ran out of time.
local function unless_spent(...)
    host.spent()
    return ...
end
local protected, extended = pcall, xpcall
function pcall(...)
    return unless_spent(protected(...))
end
function xpcall(...)
    return unless_spent(extended(...))
end

function require(name)
    if name ~= "air" then
        fail('only require("air") works')
    end
    return air
end

print = air.log
load, loadfile, dofile, collectgarbage, string.dump = nil, nil, nil, nil, nil

return entry
