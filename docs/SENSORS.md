# Sensor registry

**In progress.** Steps 1 to 5 of the [migration](#migration) are done: [air-sensors](../crates/air-sensors/src/lib.rs) holds the keys, formulas, stored units, limits, offset limits, Home Assistant names and TVOC conversion constants. `air-offsets` takes its limits and offset bounds from it, and the collector its MQTT keys and discovery, archive columns and TVOC conversion. In the panel, units and history metrics take a `Sensor`, and `SENSORS` in [lib.rs](../panel/src/lib.rs) gives the sensor of each card. [panel/src/sensor.rs](../panel/src/sensor.rs) gives each sensor its name and each grade its color and label, with the limits read from the registry; `quality.rs` looks grades up there by key. Card values and the offset editor still count positions, because display.json stores offsets in that order. The screensavers keep their own `LABELS` until their rework lands. The web panel takes sensor names, units and offset limits from `GET /api/locale`, and packages take their reading keys from the registry. Step 6 remains. It describes one place that knows what a sensor is, so the collector, the panel, the web panel, MQTT and packages stop keeping their own copies.

[Today](#today) · [Design](#design) · [Stored orders](#stored-orders) · [Presentation](#presentation) · [Migration](#migration) · [Adding a sensor](#adding-a-sensor)

## Today

The CGS1 measures PM2.5, TVOC, CO2, humidity and temperature, and Local Air derives the PMV and POA comfort indices from them. What a sensor is has no home. Its parts are spread over about 30 files and tied together by string keys or by plain numbers.

| What is known about a sensor | Where |
| --- | --- |
| Key and order | `KEYS` in [panel/src/lib.rs](../panel/src/lib.rs): pm25, tvoc, co2, humidity, temperature. `KEYS` in [station/src/mqtt/mod.rs](../station/src/mqtt/mod.rs): co2, pm25, temperature, humidity, tvoc. `CHANNELS` in the [history archive](../station/src/history/archive.rs): co2, temperature, humidity, tvoc. `READINGS` in [air-package](../crates/air-package/src/screen.rs): co2, pm25, tvoc, temperature, humidity. The fields of `Sensors` in the [station](../station/src/simulation/mod.rs) |
| Index constants | `PM25 = 0` … `TEMPERATURE = 4` in [air-offsets](../crates/air-offsets/src/lib.rs). Most panel code uses bare `i: usize` instead |
| Names | `NAMES` in [panel/src/ui/mod.rs](../panel/src/ui/mod.rs), `LABELS` in the screensavers, English names in the [MQTT discovery](../station/src/mqtt/discovery.rs) |
| Units and formatting | [units](../panel/src/ui/settings/units/mod.rs), matched on `i`. The TVOC mg/m³ conversion with its 2187 ppb endpoint exists in both the panel and [station/src/sensors/tvoc.rs](../station/src/sensors/tvoc.rs) |
| Limits | [air-offsets bands](../crates/air-offsets/src/bands.rs). Their colors and names in [quality.rs](../panel/src/ui/quality.rs), matched on the string key. The largest offset of each sensor in `MAX` |
| Order on screens | `CARDS` in [nav.rs](../panel/src/app/nav.rs), `ORDER = [2, 0, 1, 4, 3]` in diagnostics, the history and legend pages |
| History metrics | `Metric::Sensor(usize)` and `Index` in [history](../panel/src/ui/history/mod.rs). `Index::for_card` maps card 2 to POA and cards 3 and 4 to PMV |
| Web | [types.ts](../panel/web/types.ts) and [SensorsView.vue](../panel/web/components/SensorsView.vue) |

Special cases are written as numbers. CO2 is `i == 2` or `Sensor(2)` for its subscript in the cards, package screens, history, diagnostics and offsets, and for a 34 px gap instead of 20. TVOC is `i == 1` for its initialization, its units and the 2187 endpoint. A wrong number compiles. A new sensor or unit needs changes in 10 to 15 places in Rust, TypeScript and the site, and nothing lists them.

The [Lua proposal](LUA-CANVAS.md#what-a-callback-receives) promises `ctx.sensors[key]` with units, statuses and limits for every sensor, including ones a later base adds. That needs one source.

## Design

A new crate, `crates/air-sensors`, holds the facts about measurements. It has no egui, locale or I/O dependency, so the collector, the panel, `air-offsets`, `air-package` and the tools can all use it.

```rust
/// A physical measurement of the CGS1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sensor {
    Pm25,
    Tvoc,
    Co2,
    Humidity,
    Temperature,
}

/// A value derived from several sensors.
pub enum Index {
    Pmv,
    Poa,
}

/// Anything with a history and a quality scale.
pub enum Metric {
    Sensor(Sensor),
    Index(Index),
}
```

Code matches on `Sensor` instead of comparing numbers, so a new variant fails to compile everywhere it needs a decision. Each sensor answers through methods backed by one `match` per fact, kept together in one file.

| Method | Contents |
| --- | --- |
| `key()`, `from_key()` | The stable wire key: `pm25`, `tvoc`, `co2`, `humidity`, `temperature`. JSON, MQTT topics, history columns and packages use only this |
| `formula()` | The chemical formula with its subscript, such as `("CO", "2")`, so screens draw CO₂ the same way |
| `units()`, `Unit` | The canonical unit the collector stores, and the display units the owner can choose. `convert`, `format` and `limit` move here from the panel's units, including the TVOC mg/m³ endpoint and the precision of each unit |
| `bands(standard)` | Limits under the US or Chinese standard, as today in `air-offsets` |
| `max_offset()` | The largest correction, today `MAX` |
| `startup()` | How the sensor warms up: none, a warm-up, or the TVOC initialization with its own help text |
| `standard()` | The reference shown under the legend, such as GB/T 18883-2002 |
| `home_assistant()` | The device class and unit of the MQTT discovery |
| `indices()` | The indices it feeds: CO2 feeds POA, humidity and temperature feed PMV |

`Sensor::ALL` lists the sensors in one order for loops. No stored format depends on it.

## Stored orders

Several orders are already written on devices and in backups. Changing one would misread a stored file, so each stays as an explicit table next to the format that uses it, with a test that checks it against `Sensor::key`:

| Format | Order | Owner |
| --- | --- | --- |
| `display.json` offsets, v1 positions | pm25, tvoc, co2, humidity, temperature | `air-offsets` |
| History archive columns | co2, temperature, humidity, tvoc, and PM2.5 apart | the station archive |
| MQTT discovery | co2, pm25, temperature, humidity, tvoc | the station MQTT adapter |

New formats store keys, not positions.

## Presentation

Names, colors and layout belong to the panel, not to the shared crate. One panel module, `panel/src/sensor.rs`, maps each `Sensor` and `Index` to its catalog keys (full and short name, band names) and each band to its color. `quality.rs`, `NAMES`, the screensaver `LABELS` and the per-number branches read from it.

- The subscript comes from `formula()`. Its gap follows the measured width of the subscript instead of the 34 px literal, checked against the current screenshots.
- `Index::for_card` becomes `Sensor::indices`.
- Screen orders stay where the screen is designed, as lists of `Sensor`: the home cards, the diagnostics and the history. A list of sensors cannot hold a wrong number.
- The web panel and packages read the registry from the device. `GET /api/locale` lists the sensors of the cards with their key, localized name, stored unit, offset unit and offset limits, so the web panel keeps no copy; bands of the current standard already come with `GET /api/readings`. `types.ts` keeps only the response type. API 1 package validation names its `READINGS` by `Sensor`, in their published order, and the Lua `ctx.sensors` will follow the registry too.

## Migration

Each step keeps the pixels, the stored files, the MQTT topics and the API responses the same. Check them with the existing tests, the screenshot comparison of the [UI kit migration](../panel/docs/UI.md#migration) and a round trip of the stored orders.

1. **Crate.** Add `air-sensors` with `Sensor`, `Index`, `Metric`, keys, formulas, units, bands and offsets limits, with unit tests that pin today's values. `air-offsets` reexports its bands and constants from it.
2. **Collector.** Use `Sensor` and the shared TVOC conversion in the station, the MQTT adapter and the history archive. Keep the stored orders as tables.
3. **Panel data.** Replace `i: usize` with `Sensor` in units, offsets, measurements, history and the web readings. `Metric::Sensor(usize)` becomes `Metric::Sensor(Sensor)`.
4. **Panel presentation.** Add `panel/src/sensor.rs`, then move `NAMES`, `LABELS`, `quality.rs` names and colors, subscripts and `Index::for_card` onto it, screen by screen.
5. **Web and packages.** List the sensors in `GET /api/locale`, use them in the web panel, and derive the package `READINGS` from the registry.
6. **Docs.** Point API.md and EXTENSIONS.md at the registry and list the steps below.

## Adding a sensor

After the migration a new sensor, such as formaldehyde, takes these steps:

1. Add the variant to `Sensor`. The compiler lists every `match` that needs a decision: key, formula, units, bands, startup, Home Assistant class.
2. Add its catalog names and colors in `panel/src/sensor.rs`.
3. Place it on the screens that should show it: home cards, diagnostics, history.
4. Add the collector's reader and, if it is archived, a new keyed history column.

The web panel, MQTT discovery and packages pick it up from the registry without changes.
