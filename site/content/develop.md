---
title: Your own screen
description: Write a screen for the CGS1 in Rust, see it in the simulator and try it on the monitor.
---

# Write your own screen {#screen}

Screens are part of the firmware and are written in Rust. You work on them in the simulator, which runs the whole interface of the CGS1 in a window on a Mac and starts again after every save. The monitor is only needed for the last check.

This guide adds a page to **Settings** that shows one reading in large type. A tap switches to the next reading.

<div class="screens wide">

[![The finished page in the simulator with a message in Logs](/screens/simulator.png)](/screens/simulator.png)
*The finished page in the simulator with a message in Logs.*

</div>

## Start the simulator {#simulator}

To change firmware screens, build the simulator from the [Local Air sources](https://github.com/dremchee/local-air). You need Make, Rust via rustup and Node.js 24 with npm. Zig and ARM targets can wait until you try the panel on a CGS1. Run these commands from the repository root.

```sh
cargo fetch --locked
npm ci --prefix panel
make emulator
```

The first two commands prepare dependencies. Next time, run just `make emulator`. Save a change to the panel code to rebuild and restart the simulator. If the build fails, the terminal shows the error and the old window stays open. Close the window to stop rebuilding.

Stay in **Demo** for this example. Change readings in **Sensors** and watch **Logs** for messages from your screen. The [simulator guide](./simulator) covers gestures, shortcuts, USB monitoring and add-ons.

## Add the page {#page}

The interface has two parts. `panel/src/app` holds the state and answers taps. `panel/src/ui` draws. Each page is a value of `Page`. Add yours there and give it the last tile in the settings menu.

```rust
// panel/src/app/nav.rs
pub const MENU_PAGES: [Page; 14] = [
    // …
    Page::About,
    Page::Air,
];

pub enum Page {
    // …
    About,
    Air,
```

The tile takes its title from the catalog and its icon from `panel/assets`. The order of the tiles is the same as in `MENU_PAGES`.

```rust
// panel/src/ui/menu.rs
pub(super) const MENU: [(Key, &str); nav::MENU_PAGES.len()] = [
    // …
    (Key::About, "about"),
    (Key::Air, "sensor"),
];
```

The catalog has one line for a text with all nine languages: Russian, English, German, French, Spanish, Portuguese, Italian and Simplified and Traditional Chinese.

```rust
// panel/src/locale/catalog.rs
Air => ["Мой экран", "My screen", "Mein Bildschirm", "Mon écran", "Mi pantalla", "O meu ecrã", "Il mio schermo", "我的屏幕", "我的螢幕"],
```

## Draw it {#draw}

Create `panel/src/ui/air.rs`. The function draws only while its page is open and returns whether it did.

```rust
// panel/src/ui/air.rs
use super::*;
use air_ui::widget::{reading::Size, Reading};

impl Egui {
    pub(super) fn air_page(&self, app: &App, p: &Painter) -> bool {
        if app.navigation.page != Page::Air {
            return false;
        }
        let locale = app.screen.prefs.locale;
        self.page_header(p, locale.text(Key::Air));

        let i = app.navigation.selected;
        let sensor = SENSORS[i];
        let units = &app.screen.prefs.units;
        let reading = &app.station.values[i];
        Reading {
            size: Size::Large,
            name: locale.text(crate::sensor::name(sensor)),
            subscript: sensor.formula().map(|(_, sub)| sub),
            // No value while the sensor warms up, is off or has failed.
            value: reading.value.map_or("--", |_| &reading.display),
            unit: units.localized_label(sensor, locale),
            active: reading.value.is_some(),
        }
        .paint(p, 30., 150.);

        if let Some(value) = reading.value {
            let (color, name) = quality::grade(KEYS[i], value, units.china);
            Reading::bar(p, Size::Large, 30., 150., color);
            let at = pos2(30., 540.);
            let font = FontId::proportional(air_ui::text::LABEL);
            p.text(at, Align2::LEFT_CENTER, locale.text(name), font, color);
        }
        true
    }
}
```

`Reading` comes from the [interface kit](https://github.com/dremchee/local-air/tree/main/interface/ui/src/widget), like the headers, buttons, switches, lists, tables and chart columns of the other pages. The display is 720 × 720 points, and the title takes the upper 120.

Connect the file and call the function with the others.

```rust
// panel/src/ui/mod.rs
mod air;

// In the list of pages, next to the others:
                    || self.about_page(app, p)
                    || self.air_page(app, p)
```

## Answer taps {#tap}

`back` handles the arrow in the title and the swipe to the right. `tap` handles the rest of the page.

```rust
// panel/src/app/nav/tap.rs, in back()
            | Page::About
            | Page::Air

// In tap(), next to Page::Units:
            Page::Air => {
                self.navigation.selected = (self.navigation.selected + 1) % crate::KEYS.len();
                air_journal::note!("shows {}", crate::KEYS[self.navigation.selected]);
            }
```

`note!` writes to **Logs** in the simulator. On the monitor the same line goes to the debug log while it is on, so do not write names of networks or passwords there. `report!` also prints to the terminal.

Save the file, then open **Settings** and scroll to **My screen** beside **About**.

## Check it {#check}

Try these cases in the simulator.

- The reading is missing or warming up.
- Values are very low and very high, so long numbers still fit.
- The language is Russian or German, because words are often longer.

A test can do the same without a window.

```rust
// The end of panel/src/ui/air.rs
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_shows_the_next_reading() {
        let mut ui = Preview::new().unwrap();
        ui.app.navigation.page = Page::Air;
        let shown = ui.app.navigation.selected;
        for down in [true, false] {
            ui.app.input(crate::touch::Pointer::button(360., 400., down));
        }
        assert_eq!(ui.app.navigation.selected, (shown + 1) % KEYS.len());
        assert_eq!(ui.app.navigation.page, Page::Air);
    }
}
```

In `panel/src/ui/menu/tests.rs`, add `(Key::Air, Page::Air)` after `(Key::About, Page::About)` in `cases`. The new tile fills the last row, so **Add-ons** moves to the left of the next row. Adjust the layout test in the same file.

```diff
-fn add_ons_share_the_last_row_with_about_only_when_listed() {
+fn listed_add_ons_start_a_new_row() {
     // …
-    assert_eq!(frame[650 * SIDE + 530], frame[650 * SIDE]);
+    assert_ne!(frame[650 * SIDE + 530], frame[650 * SIDE]);
     // …
-    assert_eq!(limit, nav::MAX_SCROLL);
+    assert_eq!(limit, nav::MAX_SCROLL + nav::ROW_HEIGHT);
     // …
-    assert_ne!(frame[650 * SIDE + 530], frame[650 * SIDE]);
+    assert_ne!(frame[650 * SIDE + 180], frame[650 * SIDE]);
     for down in [true, false] {
-        ui.app.input(Pointer::button(530., 650., down));
+        ui.app.input(Pointer::button(180., 650., down));
```

Add `Air` after `About` in the `PAGES` string in `tools/telemetry/src/logs.rs` so the log recognizes the new page. Check taps, menu layout and the list of pages.

```sh
cargo test --locked --offline -p air-display --lib -- ui::air ui::menu
cargo test --locked --offline -p telemetry every_page_of_the_panel_is_known
```

## Try it on a CGS1 {#device}

This step needs Zig and the ARM targets from [Build from source](./build#prepare-a-mac), a monitor with Local Air installed and a USB cable.

```sh
make panel
```

The monitor runs your panel until the next restart. `make panel-base` returns to the installed one at once.

To keep your firmware, install it with the [command-line installer](./cli) or [sign an update](./signing) with your own key. A Local Air update from the project replaces the whole panel, including your screen. Before you update, merge the new sources into your copy and build it again.
