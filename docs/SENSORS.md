# Sensor registry

The CGS1 measures PM2.5, TVOC, CO2, humidity and temperature, and Local Air derives the PMV and POA comfort indices from them. One crate, [air-sensors](../crates/air-sensors/src/lib.rs), knows what each measurement is. The collector, the panel, the web panel, MQTT and add-ons read it instead of keeping their own copies. Names and colors stay in the panel, and stored files keep their own fixed orders.

[What the registry holds](#what-the-registry-holds) · [Stored orders](#stored-orders) · [Who reads it](#who-reads-it) · [What stays apart](#what-stays-apart) · [Adding a sensor](#adding-a-sensor)

## What the registry holds

`air-sensors` has no egui, locale or I/O dependency. It defines `Sensor` (PM2.5, TVOC, CO2, humidity, temperature), `Index` (PMV, POA) and `Metric`, either of the two. Code matches on these enums instead of comparing card numbers, so a new variant fails to compile wherever it needs a decision.

| Method | Contents |
| --- | --- |
| `key()`, `from_key()` | The stable key of JSON, MQTT topics, history columns and add-ons: `pm25`, `tvoc`, `co2`, `humidity`, `temperature`, and `pmv`, `poa` for the indices |
| `formula()` | The formula with its subscript, `("CO", "2")` for CO2, so every screen draws CO₂ the same way |
| `unit()` | The unit the collector stores and the history keeps |
| `bands(standard)` | The inclusive upper limits of the quality grades under the US or Chinese PM2.5 scale. Other sensors have one scale |
| `max_offset()`, `percent_offset()` | The largest fixed correction, and whether a correction may be a percentage. Temperature takes degrees only |
| `home_assistant()` | The name, device class and unit of the MQTT discovery |
| `index()` | The comfort index a sensor feeds: CO2 feeds POA, humidity and temperature feed PMV |

The `tvoc` module holds the stock conversion from ppb to mg/m³ with its 2187 ppb endpoint. The collector converts in `f32` and the panel in `f64`, so the registry gives the constants and each side keeps its own width. Unit tests pin these values, so changing one is deliberate.

## Stored orders

Some orders are already written on devices, in backups and in Home Assistant. Changing one would misread a stored file, so each stays an explicit table of `Sensor` next to its format, with a test that pins its keys:

| Format | Order | Table |
| --- | --- | --- |
| `display.json` offsets and the card positions | pm25, tvoc, co2, humidity, temperature | `ORDER` in [air-offsets](../crates/air-offsets/src/lib.rs), `SENSORS` in [panel/src/lib.rs](../panel/src/lib.rs) |
| History archive columns | co2, temperature, humidity, tvoc, with PM2.5 in its own table | `SENSORS` in the [archive](../station/src/history/archive.rs) |
| MQTT discovery, topics and the Qingping payload | co2, pm25, temperature, humidity, tvoc | `ORDER` in the [MQTT adapter](../station/src/mqtt/mod.rs) |
| Add-on `reading` keys | co2, pm25, tvoc, temperature, humidity | `READINGS` in [air-package](../crates/air-package/src/screen.rs) |

`Sensor::ALL` is only for loops. No stored format depends on it. New formats store keys, not positions.

## Who reads it

- **Collector.** MQTT keys, discovery names and classes, archive columns and the TVOC conversion come from the registry.
- **Panel data.** Units, history metrics and the comfort index of a card take a `Sensor`. Grade limits and offset limits come from the registry through `air-offsets`.
- **Panel presentation.** [panel/src/sensor.rs](../panel/src/sensor.rs) gives each sensor its name and each grade its color and label, after the stock AirEvalution tables. A test checks that its grades end at the registry's limits. [quality.rs](../panel/src/ui/quality.rs) looks grades up there by key for screens and add-ons that name a metric by its key.
- **Web panel.** `GET /api/locale` lists the card sensors with their key, localized name, stored unit, offset unit and offset limits; `GET /api/readings` brings the grades of the current scale. The [web code](../panel/web/types.ts) keeps only the response types. See [API.md](../API.md).
- **Add-ons.** API 1 validation names its reading keys by `Sensor`. The proposed [Lua snapshot](LUA-CANVAS.md#what-a-callback-receives) will take `ctx.sensors` from the registry as well.

## What stays apart

- **Positions.** Card values and the offset editor still count positions, because `display.json` stores offsets in that order. `SENSORS[i]` turns a position into a `Sensor`.
- **Display units.** The units the owner can choose (°F, mg/m³ or ppm for TVOC) and their precision stay in the panel's [units](../panel/src/ui/settings/units/mod.rs).
- **Screen orders.** The home card layout, the diagnostics list and the history pages keep their own order where the screen is designed.
- **Legend references,** such as GB/T 18883-2002 for CO2, stay in the [legend](../panel/src/ui/history/legend.rs) with their catalog text.
- **Screensavers.** They keep their own names and card numbers until their rework moves them onto `Sensor`.

## Adding a sensor

A new sensor, such as formaldehyde, takes these steps:

1. Add the variant to `Sensor`. The compiler lists every `match` that needs a decision: key, formula, unit, limits, offsets, Home Assistant class and index.
2. Give it a name and grade colors in `panel/src/sensor.rs`, and its display units if the owner can choose them.
3. Place it on the screens that should show it: the cards, diagnostics and history.
4. Add the collector's reader, and a new keyed history column if it is archived.
5. Add it to the stored orders that should carry it. MQTT discovery and add-on readings take a new entry at the end. Offsets need a new keyed format, because version 1 of `display.json` holds exactly five positions.

The web panel then shows its name, units and offset limits from `/api/locale` without changes.
