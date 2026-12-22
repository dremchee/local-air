---
title: JSON add-ons
description: Manifest, screens, settings and quick control buttons of a CGS1 add-on described in JSON.
---

[← Add-on SDK](../sdk.md)

# Describe an add-on in JSON {#manifest}

A JSON add-on contains no program code. You list the parts and the monitor draws them with its own components. This format works on a CGS1. The pictures show the `rooms` template.

`manifest.json` holds the name of the add-on and says which files belong to it.

```json
{
  "id": "home.rooms",
  "version": "1.0.0",
  "api": 1,
  "name": { "en": "Rooms", "ru": "Комнаты" },
  "icon": "assets/rooms.svg",
  "screens": ["screens/climate.json"],
  "settings": "settings.json",
  "quick": [
    { "id": "climate", "kind": "open", "screen": "climate", "icon": "assets/rooms.svg" },
    { "id": "compact", "kind": "toggle", "setting": "compact", "icon": "assets/compact.svg" }
  ]
}
```

| Field | Value |
| --- | --- |
| `id` | At least two parts separated by dots, such as `home.rooms`. Up to 64 characters |
| `version` | Three numbers, such as `1.0.0` |
| `api` | `1` for JSON |
| `name` | Shown in the list of add-ons |
| `icon` | Optional SVG file |
| `screens` | Up to 8 screen files. The file name without `.json` is the ID of the screen |
| `settings` | Optional file with settings |
| `quick` | Up to 6 quick control buttons |

An ID of a screen, setting, option or button is up to 32 lowercase Latin letters, digits and `_`, and starts with a letter. The same applies to each part of the add-on's ID.

Everything the owner reads has an English and a Russian text: `{ "en": "Rooms", "ru": "Комнаты" }`. Other interface languages show the English one. An unknown field is an error, so a misspelled name does not go unnoticed.

## Screens {#screens}

<div class="screens">

[![The Climate screen of Rooms in the home row](/screens/sdk-rooms.png)](/screens/sdk-rooms.png)
*The Climate screen of Rooms in the home row.*

[![Quick controls with the two buttons of Rooms below the stock ones](/screens/sdk-quick.png)](/screens/sdk-quick.png)
*Quick controls with the two buttons of Rooms below the stock ones.*

</div>

A screen has a `title` and a `body`. The body is one element, usually a column with other elements inside.

```json
{
  "title": { "en": "Climate", "ru": "Климат" },
  "body": {
    "column": {
      "gap": 20,
      "children": [
        { "text": { "value": { "en": "{room}", "ru": "{room}" }, "style": "title" } },
        { "reading": { "setting": "reading", "size": "large" }, "unless": "compact" },
        {
          "row": {
            "children": [
              { "reading": { "key": "temperature" } },
              { "reading": { "key": "humidity" } }
            ]
          }
        }
      ]
    }
  }
}
```

| Element | Fields |
| --- | --- |
| `column`, `row` | `children`, `gap` 0–60 pixels, `justify` (`start`, `center`, `end`, `space_between`), `align` (`start`, `center`, `end`, `stretch`) |
| `grid` | `children`, `columns` 1–4, `gap` |
| `text` | `value`, `style` (`title`, `label`, `body`, `note`), `muted`, `center` |
| `reading` | `key` or `setting`, and `size` (`small`, `large`) |
| `icon` | `file` with an SVG, `size` 16–240 pixels |

A reading is `co2`, `pm25`, `tvoc`, `temperature` or `humidity`. It is drawn as on the home screen, with its unit and colour bar. With `setting` in place of `key`, the owner picks the reading: name a `choice` setting whose options have these IDs.

Any element can also have these fields beside its name.

| Field | Effect |
| --- | --- |
| `size` | Length in pixels along its row or column |
| `fill` | Share of the free space, a weight of up to 10. Use it in place of `size` |
| `when` | Shown only while this toggle setting is on |
| `unless` | Shown only while this toggle setting is off |

In a text, `{room}` is replaced with the value of the setting `room`. A hidden element takes no space.

The display is 720 × 720 pixels. In the home row a screen gets 660 × 610 of them below the status bar. When it is opened from the settings or a button, it gets 660 × 570 below its title. A screen can have up to 48 elements in up to 6 levels.

## Settings {#settings}

<div class="screens">

[![The settings page the monitor built for Rooms](/screens/sdk-settings.png)](/screens/sdk-settings.png)
*The settings page the monitor built for Rooms.*

</div>

List the settings in `settings.json`. The monitor builds the page, checks what the owner enters and stores the values.

```json
{
  "items": [
    {
      "id": "compact",
      "type": "toggle",
      "label": { "en": "Compact layout", "ru": "Компактный вид" },
      "default": false
    },
    {
      "id": "reading",
      "type": "choice",
      "label": { "en": "Main reading", "ru": "Главный показатель" },
      "options": [
        { "id": "co2", "label": { "en": "CO2", "ru": "CO2" } },
        { "id": "humidity", "label": { "en": "Humidity", "ru": "Влажность" } }
      ],
      "default": "co2"
    },
    {
      "id": "limit",
      "type": "number",
      "label": { "en": "CO2 alert", "ru": "Порог CO2" },
      "min": 600, "max": 2000, "step": 50, "unit": "ppm",
      "default": 1000
    },
    {
      "id": "airing",
      "type": "time",
      "label": { "en": "Airing reminder", "ru": "Проветривание" },
      "default": "07:30"
    },
    {
      "id": "room",
      "type": "text",
      "label": { "en": "Room name", "ru": "Комната" },
      "max": 24,
      "default": "Office"
    }
  ]
}
```

| Type | Own fields | Default |
| --- | --- | --- |
| `toggle` | None | `true` or `false` |
| `choice` | `options`, from 2 to 16 | ID of an option |
| `number` | `min`, `max`, `step` and an optional `unit` of up to 8 characters | A whole number of steps from `min` |
| `time` | None | `"HH:MM"` |
| `text` | `max` length, from 1 to 64 | Text within that length |

An add-on can have up to 32 settings. They affect only the add-on itself: the CO₂ alert and the airing time of Rooms are values on its screen and do not start a signal. If an update changes a setting so that the stored value no longer fits, the monitor uses the default.

## Quick control buttons {#quick}

A button of kind `open` opens a screen of the add-on. A button of kind `toggle` switches a toggle setting and is drawn on a filled circle while it is on. All installed add-ons together have room for six buttons.

Draw the icon as the stock ones: an SVG with a 24 × 24 view box, lines 1.85 wide with round ends, no fill and one colour. Icons from [Lucide](https://lucide.dev) fit well.

## File limits {#limits}

| Part | Limit |
| --- | --- |
| JSON file | 64 KiB |
| SVG icon | 256 KiB |
| Whole add-on | 64 files and 1 MiB |

Paths are relative to the project folder. Links and paths outside the folder are refused. The fonts of the monitor do not have every character: write `CO2` in your own texts, without the subscript.
