# LCD UI kit

Design agreed on December 20, 2026. Tokens are implemented in [air-ui](../../interface/air-ui/src/): [colors](../../interface/air-ui/src/color.rs), [text styles](../../interface/air-ui/src/text.rs) and [layout](../../interface/air-ui/src/layout.rs). Every page frame of the panel comes from the kit: [components](../../interface/air-ui/src/widget/mod.rs) paint the headers, buttons, rows, lists, dialogs, footers, two-choice tiles, chart columns, quality scales, sensor readings and the status bar, and [containers](../../interface/air-ui/src/container.rs) place the settings lists, the menu and the sensor cards. Screens still draw their own illustrations, listed under [what stays in the screens](#what-stays-in-the-screens). [Extension packages](../../EXTENSIONS.md#version-1-declarative-add-ons) · [Web and LCD design](../DESIGN.md)

The panel draws every screen with egui painters at absolute coordinates. Reusable pieces already exist in [widgets.rs](../src/ui/widgets.rs), [typography.rs](../src/ui/typography.rs) and [settings](../src/ui/settings/mod.rs), but they are methods of the `Egui` struct that take raw positions. Touch rectangles are computed separately in the navigation code. Colors and fonts are literals spread over the code: about 54 `Color32::from_rgb` calls and 52 `FontId::proportional` calls in `src/ui`. Two different muted grays are already in use, `161, 166, 168` in settings and `161, 163, 177` on the update page.

Extension packages need elements they can describe in JSON. Each element must know its size, style and touch area. The UI kit is a separate layer between egui and the screens that provides this. Stock screens and the package interpreter build the interface from the same layer, so a package gets the same elements as the stock screens.

## Layers

| Layer | Contents | Who uses it |
| --- | --- | --- |
| Tokens | One `Theme` with colors by role, text styles, spacing, radii and control sizes | Components only. Screens never use raw colors, font sizes or pixel offsets |
| Components | Structs with parameters that measure, paint and report their touch areas | Stock screens and the package interpreter |
| Layout | Containers that place children by the rules below | Stock screens and the package interpreter |
| Screens | Stock pages written in Rust and package screens built from JSON | Navigation |

The kit lives in its own crate, for example `interface/air-ui`. The panel and the SDK preview depend on it. The crate does not depend on navigation, Wi-Fi, the station or any other panel module, which keeps the boundary in place. It depends on egui for painting and text measurement only.

## Tokens

Tokens are named by role, not by value. The initial values are the ones the panel uses today, so moving to tokens must not change a single pixel.

| Group | Tokens and current values |
| --- | --- |
| Colors | `background` 19, 21, 22 · `surface` (tiles and rows) 41, 44, 46 · `field` 29, 32, 34 · `text` white · `muted` · `accent` white · `on_accent` = `background` · `danger` 73, 35, 54 and `on_danger` 255, 151, 155 · air quality scale colors |
| Text | `body` 28 / 40 · `note` 24 / 34 · `label` 30 for titles, rows and buttons · `reading` scales for numeric values and timers |
| Spacing | `margin` 30 · `gap` 20 · `inset` 30 · `paragraph` 20 |
| Shapes | `radius` 24 · `pill` for switches |
| Sizes | `row` 80 · `header` 120 · `tile` 333 × 100 · `switch` 108 × 60 |

A package may override colors and text tokens for its own screens. It cannot change tokens of stock screens. Panel-wide themes come in a later API version.

## Components

| Group | Components |
| --- | --- |
| Content | Text, Value (a reading with unit and state), Icon, Image, Chart, Bar, Spinner |
| Controls | Button (primary, secondary, destructive), Switch, Slider, Choice, Key |
| Composite | Header, SettingsRow (plain, switch, choice), MenuTile, QuickTile, Card |
| Containers | Column, Row, Grid, Stack, Scroll |

The existing `Button`, `toggle`, `switch_row`, `plain_row`, `option`, `page_header`, `keycap`, `spinner` and scroll indicators become components with parameters. Each component has the same three steps:

1. **Measure.** Given the available width, return the size the component needs.
2. **Place and paint.** Given its final rectangle, paint into it.
3. **Hit areas.** Return the rectangles that react to touch and the action of each one.

Painting and touch use the same rectangles, as the settings list already does. A component never reads global panel state. It receives values, locale and motion progress as parameters.

## Layout rules

The layout is tuned for the 720 × 720 display and for touch. It is not a general web layout engine.

**Screen frame.**

- Every page has a fixed header 120 px high with the back icon at 30, 30 and a one-line title starting at x = 130.
- The body starts at y = 120 and scrolls under the header. Content fades under the header while it moves.
- An optional fixed footer holds the main actions. The body fades above it.
- The side margins are 30 px, so the content is 660 px wide. Full-bleed elements such as charts and the home screen may ignore the margins.

**Containers.**

- `Column` and `Row` place children in order with a `gap`, 20 px by default. `padding` is optional. `align` sets the cross axis: start, center, end or stretch. `justify` sets the main axis: start, center, end or space-between.
- `Grid` has a fixed number of columns of equal width. Menu tiles use two columns of 333 px with an 18 px gap.
- `Stack` layers children on top of each other, for example a value over a chart.
- `Scroll` makes its content scroll vertically. Only one scroll area may be active per screen.

**Sizing.** A child is `fixed` (a size in px), `fit` (its measured size) or `fill` (a share of the space left). Layout runs in two passes: measure every child, then assign rectangles. All rectangles are rounded to whole pixels.

**Text.**

- Titles, rows and buttons use one line. If the text does not fit, the font shrinks down to a minimum size, then the line ends with an ellipsis.
- Menu tiles wrap onto at most two lines, and a line that still does not fit ends with an ellipsis.
- Paragraphs wrap. A blank line separates paragraphs with a 20 px gap, and a single newline is a hard break.
- The next element is placed at the measured bottom of a text block, never at an assumed height.

**Touch.**

- Every interactive component has a touch area at least 80 × 80 px. A small visual element, such as a switch, gets a larger touch area around it.
- A tap counts only when it starts and ends inside the same touch area.
- Touch areas never overlap. The layout reports an error for overlapping areas in tests and package validation.
- Areas hidden under the fixed header or footer do not react.

**Limits for packages.** A package screen has a maximum tree depth and node count, and every image has a maximum decoded size. A tree that breaks these limits or any rule above is rejected during validation with the path to the failing node.

## Migration

Each step keeps the pixels the same. Check it with the existing tests and with screenshots before and after.

1. **Tokens.** Create the crate with `Theme`, move every color, font size and spacing literal into it, and settle duplicate values such as the two muted grays.
   - Colors are done. Every fixed color of the screens now comes from `air_ui::color`, and screenshots of all preview modes match the previous build. Near-duplicates live in `color::variant` until the palette is settled, for example seven muted grays.
   - Colors that stay in the screen code: the air quality bands from the stock firmware in [sensor.rs](../src/sensor.rs), the diagnostics test pattern, colors computed from a token during animation, and expected values in tests.
   - Text styles and spacing are done for the shared roles: body and note paragraphs, the 30 px label, page margins, the header, settings rows, the switch and the menu tile grid. The settings list constants in [settings](../src/app/settings/mod.rs) and the menu grid in [navigation](../src/app/nav.rs) now take their values from `air_ui::layout`.
   - Sizes that stay in the screen code: display sizes of readings, forecast and chart text, the DIN digits of the clock and screensavers, and coordinates of individual screens. They move with their screens in steps 2 and 3, when each screen gets components and containers.
2. **Components.** Turn the existing widgets into components one at a time, on the screens that use them today.
   - Done: text fitting (`label`), `Button`, `Switch` with its touch area, `SwitchRow`, `PlainRow`, `OptionRow`, `Header`, `Keycap`, `Scroll` for list and page indicators, `Spinner`, `MenuTile` with its two-line title, and `Reading` with its air quality bar in the large and small sizes of the home screen. The DIN typeface of readings is the `text::digits` role. Images reach components as an `Icon` value with its texture, size and tint.
   - The panel's own methods, such as `switch_row` and `option`, stay as thin wrappers. They pass the animation progress, the row rectangle and the icons to the component, so screens did not change.
   - [`QuickButton`](../../interface/air-ui/src/widget/quick.rs) is a round quick panel button for extension packages: an icon, on a filled circle while its switch is on. The quick panel is one grid of these buttons, the stock Wi-Fi, brightness and Settings first: at most three in a row, four as two rows of two, a shorter last row centered and the grid centered vertically. Button icons share one size and weight: a 24 by 24 SVG grid with 1.85 wide strokes, drawn at 76 px, or at 48 px inside the 80 px circle while on. While there are only the three stock buttons, the panel keeps their stock positions. Screen-specific drawing, such as charts, the forecast and screensavers, stays in the panel until those screens move to containers.
3. **Layout.** Move simple screens to containers first, starting with settings pages, then the menu, quick panel and the remaining screens.
   - Done: `Grid`, `Column` and `Row` with `fixed` and `fill` lengths, justify and align, covered by unit tests. They take and return the `Area` of [`geometry`](../../interface/air-ui/src/geometry.rs) and name no egui types. `Grid` also finds the cell under a touch. The settings list rows and cells and the menu tile grid, both for painting and for taps, now come from `Grid`.
   - A settings page can now be a [`List`](../../interface/air-ui/src/widget/list.rs) of lines: switches, links, choices and notes, each with the action of a tap. The page builds the list once from its settings, and the same list paints the page and answers taps, so rows cannot drift between painting and touch. The PM2.5 pages use it, built in [pm25.rs](../src/app/settings/pm25.rs), the screen pages, built in [pages.rs](../src/app/settings/screen/pages.rs), and the units pages, built in [units.rs](../src/app/settings/units.rs). A row the page paints itself, such as the brightness slider or the power segments, is a blank line in the list. The description names no egui types: areas and points come from [`geometry`](../../interface/air-ui/src/geometry.rs), a note takes a tone instead of a color, and painting lives in [paint.rs](../../interface/air-ui/src/widget/list/paint.rs). A list can scroll inside an area: it then skips rows outside the painter's clip and answers taps only inside the area, as the weather provider list and the time zone list do. A long list of choices, such as time zones, uses pick lines: the chosen row is filled instead of marked. A row the page draws itself but that still opens something, such as a Wi-Fi network, is a custom line: the page paints it right after the list places it, and the list answers its taps. A page can draw over a row right after the list paints it, such as the check spinner or an error. Extension settings pages will use the same list.
   - The quick panel buttons read their icon positions and touch areas from one table in [nav.rs](../src/app/nav.rs).
   - The main date and time page is a list too: which rows it shows and which open pickers depends on the clock state, and the list answers taps for exactly the rows it painted.
   - Rows with a key can move when a list changes. The page passes the list before and after the change to [`Rows`](../../interface/air-ui/src/widget/list/rows.rs): rows with the same key slide to their new places, missing rows fade out, then new rows fade in, a row marked `under` another one slides out from under it and back instead, and a change undone halfway continues from the same place. Taps use the final places at once. The date and time rows below the automatic switch use it. The [page slide replay](../examples/page_slide.rs) measures its frames. Switches, segments and rows share one [`Spring`](../../interface/air-ui/src/motion.rs).
   - Settings pages and add-on screens share one [tree](../../interface/air-ui/src/tree.rs) of columns, rows and grids. It measures its leaves, gives each one an area and names no egui types. The leaves differ: a page holds list lines, an add-on screen texts, readings, icons and drawings.
   - A page whose lines differ in height is a [`Node`](../../interface/air-ui/src/widget/list/tree.rs) of that tree with lines and paragraphs as leaves. A column that holds nothing takes no space. It is laid out into a `List`, so taps, scrolling, painting and moving rows work the same way. A paragraph is as high as its text. Touch handling has no fonts, so the renderer hands the application state a [`Measure`](../../interface/air-ui/src/text/measure.rs) that lays the text out the way painting does. The main date and time page and the units pages are trees, with the clock notice and the air standard note as their last lines.
   - Every text entry is one [`Field`](../../interface/air-ui/src/widget/field.rs): the Wi-Fi name and password, the MQTT settings, the city search and the text settings of add-ons. It holds the text, the caret and the selection, limits the length in bytes or characters and overwrites its text when it is dropped. The panel's [keyboard](../src/app/wifi/keyboard.rs) edits it. A page shows at most one field, so the page decides [which one has the focus](../src/app/focus.rs), and touches on the field, the eye of a password and the keys take the same path on every page. The numeric keypad of the sensor corrections edits a number and is separate.
   - The MQTT broker, format and sign-in pages are lists too. A page that draws a title or a status first paints its list after them, so the draw order and the pixels stay as before.
   - [`Table`](../../interface/air-ui/src/widget/table.rs) paints names and values in two columns with dividers, as on the About page. A value that wraps grows its row. Package screens can use it to show device data.
   - The private cloud page, the MQTT details, the location page, web access, the Wi-Fi security choice and the sensor offsets are lists too. A list button can be dimmed and still report taps, so the page decides whether its action runs now.
   - Every settings list now reads its taps from the list it paints. The language page is a list of choices in two columns.
   - An info line shows a name and a value on a tile with nothing to open, as on the Wi-Fi network details. A dimmed info line is an option the device cannot use, such as WEP. The diagnostics overview is a scrolling list that lays out its hidden rows too, as the stock page did: their text still enters the font atlas, so later screens keep every pixel. The sensor detail pages keep their rows, because the stock pages lay out the value before the name and the glyph atlas order would change a few pixels.
   - Paragraph layout lives in [`text`](../../interface/air-ui/src/text.rs): a style wraps text into paragraphs separated by blank lines. The full-screen [dialog](../../interface/air-ui/src/widget/dialog.rs) is a component: an icon on a tinted circle, a title and body text. The [footer](../../interface/air-ui/src/widget/footer.rs) holds the buttons at the bottom of a page: one `Action` across it, read with `tapped`, or Cancel and the action side by side as `Actions`, read with `choice`. Every footer button uses it: the guide's Next and Skip, Diagnostics, updates, Wi-Fi, the weather and clock pages, the sensor calibrations and every dialog.
   - The city list and the search results are a list that starts at the first row under the title fade and holds only the rows on screen, so a few hundred places cost no more than a screen of them. An online result is a custom line with its region under the name. The row cache that scrolls the list without the GPU paints each cached row from the same choice line.
   - Add-on screens are laid out in [air-addon-ui](../../extensions/air-addon-ui/src/lib.rs), which the panel and the SDK preview share. Each frame turns the nodes that show into the shared [tree](../../interface/air-ui/src/tree.rs), then measures and places them. In the home row they are painted like the summary, at their own place and moved as a whole.
   - Every hand-made page header is a [`Header`](../../interface/air-ui/src/widget/header.rs): a page narrows its title for its own controls, the chart pages use the slightly larger title, and the header returns the title's rectangle for a subscript such as CO₂. The setup guide uses a `StepHeader` with its step dots. The round "i" of the history and the air quality forecast is an [`InfoButton`](../../interface/air-ui/src/widget/info.rs) that also gives the corner a tap opens it from.
   - Chart columns are [`Capsule`](../../interface/air-ui/src/widget/chart.rs)s, painted by egui or straight into the pixel surface of a scrolling chart, on the history and the forecast. The legend's quality bands with their names, limits and the value marker are a [`Scale`](../../interface/air-ui/src/widget/scale.rs). The two-choice tile of the history, forecast, power, offsets and daylight saving pages is [`Segmented`](../../interface/air-ui/src/widget/segmented.rs), which also composes its sliding selection from two prepared looks. The home status bar paints [`PageDots`](../../interface/air-ui/src/widget/status.rs) and a `Battery`, and the small sensor cards sit in a `Grid`.
4. **Packages.** Parse package JSON into the same component tree.
   - The Add-ons page and the settings page of an add-on are [lists](../src/ui/package.rs) built from the add-on registry and the settings schema, the same rows as the stock settings. See [what works today](../../EXTENSIONS.md#what-works-today).

Steps 1–3 are useful without extensions: styles live in one place and screens become easier to change.

### What stays in the screens

Some drawings are a composition of one screen rather than repeated elements, so they keep their own geometry inside the frame the kit gives them: the screensavers, the vendor comfort table, the forecast's temperature curves and sky icons, the history plot's scale and grid, the drag handle of a web installation, and the illustrations of the guide. They use the kit's colors, text roles and chart parts. A drawing that a second screen or a package needs moves into the kit first, as the chart columns and the quality scale did.
