---
title: Урок Lua
description: Дополнение для CGS1 на Lua шаг за шагом, от первого текста до настроек, рисования, касаний и второго экрана.
---

[← SDK для дополнений](../sdk.md)

# Дополнение на Lua {#start}

В этом уроке вы сделаете дополнение, которое показывает CO₂ на шкале с порогом, а порог меняет владелец. Все функции описаны в [справочнике Lua](./lua-api.md).

::: warning Только в симуляторе
CGS1 пока не запускает дополнения на Lua. Их можно писать, проверять и упаковывать, но `lair install` не отправит их на прибор.
:::

<div class="screens">

[![Готовое дополнение: CO₂ выше порога](/screens/sdk-lua-main.png)](/screens/sdk-lua-main.png)
*Готовое дополнение: CO₂ выше порога.*

[![Касание шкалы открывает второй экран](/screens/sdk-lua-details.png)](/screens/sdk-lua-details.png)
*Касание шкалы открывает второй экран.*

</div>

Создайте проект и не закрывайте симулятор, пока правите файлы.

```sh
lair new my-scale --template lua --name "My scale"
lair dev my-scale
```

В шаблоне два файла. `manifest.json` называет программу и перечисляет, что ей нужно. Разрешите ей читать все пять датчиков.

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

`main.lua` — сама программа. На следующих шагах вы замените программу из шаблона.

## 1. Покажите текст {#first-screen}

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

`require("air")` загружает библиотеку, `ui` — короткое имя для её компонентов. `air.screen` добавляет экран с идентификатором `main`. Его функция `view` возвращает то, что видно на экране. Сохраните файл, и текст появится в симуляторе.

`view` вызывается снова, когда меняется показание, настройка, время или язык. Каждый раз описывайте весь экран для текущих данных. Что именно перерисовать, симулятор решит сам.

## 2. Расположите показания {#layout}

Экран показывает один компонент. Чтобы показать несколько, сложите их в колонку. Данные приходят в `ctx`.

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

`ui.reading` рисует показание так же, как главный экран, поэтому форматировать его не нужно. `ctx.sensors.co2.value` — число для ваших вычислений. **Пока датчик прогревается или данных нет, оно равно `nil`**, поэтому проверяйте его перед сравнением. Нажмите в симуляторе 3, затем 0: данные CO₂ пропадут, и появится третье сообщение.

Чтобы поставить показания рядом, используйте `ui.row`, для таблицы подойдёт `ui.grid`.

## 3. Дайте владельцу менять порог {#limit}

Объявите настройку перед экраном.

```lua
air.settings {
    limit = ui.number {
        label = { en = "CO2 limit", ru = "Порог CO2" },
        min = 600, max = 2000, step = 50, default = 1000, unit = "ppm"
    }
}
```

Затем замените `1000` в `view` значением настройки.

```lua
elseif co2 >= ctx.settings.limit then
```

Страница для её изменения появится сама: **Настройки → Дополнения → My scale**. Сообщение сразу учитывает новый порог.

## 4. Нарисуйте шкалу {#draw}

`ui.canvas` — компонент, который вы рисуете сами. Задайте размер и функцию, которая получит холст `c`.

```lua
local function scale(c, ctx)
    local value = ctx.sensors.co2.value
    local limit = ctx.settings.limit
    -- Место значения CO2 на шкале от 0 до 2000 ppm.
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

Поставьте функцию перед `air.screen`, а холст добавьте последним элементом колонки.

```lua
ui.canvas { width = 660, height = 120, draw = scale }
```

Точка 0, 0 — левый верхний угол холста. x растёт вправо, y — вниз. Следующие команды рисуют поверх предыдущих: здесь сначала идёт серая дорожка, затем цветная часть, затем отметка порога.

В ряду главных экранов доступно 660 пикселей в ширину и 610 в высоту. Колонка выше занимает 528: 52 на заголовок, 300 на крупное показание, 120 на холст и два промежутка по 28.

## 5. Ответьте на касание {#tap}

Касанию нужна область. Добавьте её в конец функции `scale`. Она закрывает весь холст и ничего не рисует.

```lua
c:hit("scale", 0, 0, c.width, c.height)
```

Затем добавьте экрану обработчик `tap` рядом с `view` и второй экран, который он откроет.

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

В `event.id` — имя области, которой коснулись, так что один обработчик справится с несколькими. Кнопка «Назад» на открытом экране возвращает к первому.

## Программа целиком {#program}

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
    -- Место значения CO2 на шкале от 0 до 2000 ppm.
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

Запустите `lair check my-scale`. Команда выполнит каждый экран с примерными показаниями, а затем без них, поэтому забытая проверка на отсутствие данных сразу обнаружится.

## Запоминайте прошлые показания {#state}

Переменная вне функций сохраняет значение между вызовами. Эта программа собирает показания CO₂, пока открыт её экран, и рисует их линией. Касание очищает график.

<div class="screens">

[![График показаний CO₂, собранных, пока экран был открыт](/screens/sdk-lua-chart.png)](/screens/sdk-lua-chart.png)
*График показаний CO₂, собранных, пока экран был открыт.*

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

После перезагрузки дополнения такие переменные начинаются заново, а хранить собственные данные дополнение пока не может. Чтобы показать записанную историю, откройте стандартный график с помощью [`air.openHistory`](./lua-api.md#navigation).
