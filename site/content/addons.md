---
title: Add-ons
description: Add screens, a home page, a screensaver and settings to a CGS1 with a program of your own in Rust, without building the firmware.
---

# Write an add-on {#addon}

An add-on is a small program in Rust that runs next to the panel. It adds screens, a page of the home screen, a screensaver and settings of its own. You do not build the firmware, and an update of Local Air keeps the add-on. The monitor runs several add-ons side by side, each in a process of its own, within 48 MB of memory for all of them.

The add-on does not draw pixels. You call the methods of the library, such as `canvas.text` or `canvas.switch_row`, and they make a list of commands that the panel draws with its own fonts. A package holds only your code.

Add-ons built with the current library need Local Air newer than 0.2.14 on the monitor. Version 0.2.14 refuses them with “needs a newer panel”.

To change the firmware itself instead, see [Your own screen](./develop).

## Create a project {#create}

Install [rustup](https://rustup.rs) and [start the Mac simulator](./simulator#start). On Apple silicon you can [download the app](https://github.com/dremchee/local-air/releases/latest/download/local-air-simulator-macos.zip). Use **Demo** for your first project.

Open the **Project** tab, choose **Open…** and pick an empty folder. The simulator writes a first add-on there, builds it and runs it. Edit `src/main.rs` in your editor: after every save the add-on is built again and restarted. When a build fails, a notice says so and its **Open Logs** button shows the errors.

**Running** means the add-on is running locally in the simulator. Click the **×** next to the status to close the project and keep it from reopening on startup. The project folder and any copy installed on the monitor stay in place.

**Open on the display** opens the add-on’s home page, screen, screensaver or menu in the Mac window. When you [connect over USB](./simulator#monitor), the simulator reopens the local project. Check **Device** to see which add-ons are installed on the CGS1 itself. On the monitor, **Settings → Add-ons** lists the add-ons that have screens or settings.

## The parts of an add-on {#parts}

An add-on implements the `Addon` trait. `manifest` says what it has, and the other methods draw it.

```rust
use air_addon::{Addon, Canvas, Color, Data, Kind, Manifest, Setting, TOP};

struct App;

impl Addon for App {
    fn manifest(&self) -> Manifest {
        Manifest {
            name: "My add-on".into(),
            screens: vec!["Air".into()],
            home: true,
            saver: true,
            settings: vec![Setting {
                key: "unit".into(),
                title: "Show the unit".into(),
                kind: Kind::Toggle(true),
            }],
            ..Default::default()
        }
    }

    fn screen(&mut self, _screen: usize, canvas: &mut Canvas<'_>, data: &Data) {
        let Some(reading) = data.readings.first() else {
            return;
        };
        let mut text = reading.text.clone();
        if data.toggle("unit") {
            text = format!("{text} {}", reading.unit);
        }
        canvas.text(360., TOP + 200., 120., Color::WHITE, &text);
    }
}

fn main() -> std::io::Result<()> {
    air_addon::run(App)
}
```

| In the manifest | Method | What it draws |
| --- | --- | --- |
| `screens` | `screen` | Screens opened from the page of the add-on. The number says which one. |
| `home` | `home` | A page of the home screen, left of the clock and weather |
| `saver` | `saver` | A screensaver, chosen in **Settings → Screensaver** |
| `settings` | — | Switches and choices that the panel draws and keeps |
| `history` | — | Asks for the last day of each sensor |

Screens and settings share the rows of the add-on's page, which scrolls after six, up to 64. The display is 720 × 720 points. On a settings screen the panel reserves `TOP` (120 points) for the title and back arrow. A home page starts below the status line at `HOME_TOP` (72 points). Panels through 0.2.24 clip both views at 120 points.

A method runs when something changed: a touch, a reading, a setting or the minute. For an animation, ask for the next frame with `canvas.repaint_after`.

## Draw and touch {#canvas}

| Method | Result |
| --- | --- |
| `text`, `text_left`, `text_right` | One line of text |
| `digits` | The condensed digits of the panel |
| `paragraph` | Wrapped text |
| `rect`, `frame`, `circle`, `ring` | Rectangles and circles, filled or outlined |
| `line`, `arc`, `polygon` | A line through points, a part of a circle, a filled shape without dents |
| `image` | A picture of your own, up to 512 pixels a side. There is no limit on their number: the panel keeps 32 MB of pixels, and one that made room is sent again when drawn. One frame carries up to 4 MB of new pictures, and the rest follow in the next frames |
| `shader` | An effect of your own on the graphics processor |
| `clip`, `unclip` | Draw only inside a rectangle |
| `width`, `digits_width`, `fit` | Measure text and shrink it to fit |

A frame holds up to 2048 drawings, 4096 points in one line or shape and 32,768 in all, and 32 KB of text. The panel stops an add-on that sends more.

`canvas.tap()` says where the finger tapped, `canvas.finger()` where it is, and `canvas.drag()` how far it moved. `canvas.button`, `canvas.toggle` and `canvas.slider` are controls that you place yourself.

## Use the controls of the firmware {#controls}

The rows, buttons and dialogs of the settings pages are ready to use. `Area` cuts the page into places for them.

```rust
use air_addon::{ui, Area, Button};

let mut page = Area::page();
canvas.switch_row(page.take_top(ui::ROW), "Sound", &mut self.sound);
canvas.segmented(page.take_top(ui::ROW), &["Day", "Week"], &mut self.span);
let [left, right] = page.take_bottom(ui::ROW).columns();
if canvas.action(left, Button::Destructive, "Delete") {
    self.asking = true;
}
canvas.action(right, Button::Primary, "Done");
```

| Method | Control |
| --- | --- |
| `action` | A primary, secondary or destructive button |
| `info_row` | A name and a value |
| `link_row` | A row with an arrow |
| `check_row` | A choice with a mark |
| `switch_row` | A name and a switch |
| `segmented` | Choices side by side |
| `dialog` | A question over the whole page. Draw it instead of the page. |
| `list` | Rows that the finger scrolls |

The [gallery example](https://github.com/dremchee/local-air/blob/main/crates/addon/examples/gallery.rs) shows all of them.

## Inner pages {#pages}

A screen can open pages of its own. `canvas.open` takes a number that you choose, other than 0, and the title of the page. `canvas.route` says which page to draw:

```rust
const NETWORK: u32 = 1;

if canvas.route() == NETWORK {
    canvas.info_row(page.take_top(ui::ROW), "Name", "Home");
    return;
}
if canvas.link_row(page.take_top(ui::ROW), "Network", "Home") {
    canvas.open(NETWORK, "Network");
}
```

The panel writes the title above the page. Its back arrow and the swipe to it return to the page before, and from the first page they leave the screen. `canvas.back` does the same from a button of yours. Pages can open further pages. What an inner page shows, such as the chosen item, stays in your struct. Another screen starts at its root. The screensaver has no inner pages.

The home page keeps its own history. Use `canvas.open` and `canvas.route` in `home` just as in `screen`. Draw the title and back button yourself below the status line and call `canvas.back()` on a tap. On panels newer than v0.2.25, a right swipe returns one level and a left swipe stays inside the add-on. Horizontal swipes switch Local Air pages only at the root. Rebuild the add-on with the updated library to enable this behavior.

## Text input {#text}

`canvas.ask` shows the keyboard of the panel. Give the request a number of your own, a title, the text the field starts with and the keyboard: `Keys::Text`, `Keys::Secret` or `Keys::Number`. After the user presses the last key, `canvas.typed` returns the text for that number:

```rust
const NAME: u32 = 1;

if let Some(text) = canvas.typed(NAME) {
    self.name = text.into();
}
if canvas.link_row(page.take_top(ui::ROW), "Name", &self.name) {
    canvas.ask(NAME, "Name", &self.name, air_addon::Keys::Text);
}
```

`typed` has the text in one frame only, so read it in the screen that asked and keep it yourself, with `air_addon::save` if it must outlast a restart. The back arrow leaves the keyboard without a text. The panel accepts up to 256 characters. Call `ask` on a tap in `screen` or `home`. Both Submit and Back return to the page that requested input. Home page input requires a panel newer than 0.2.24. Screensavers cannot open the keyboard.

## Animation {#animation}

`canvas.now()` is a steady clock, and `canvas.repaint_after` asks for the next frame. To move something of your own, compute its place from the time:

```rust
let x = 360. + 200. * (canvas.now().as_secs_f32() * 2.).sin();
canvas.circle(x, 360., 20., Color::WHITE);
canvas.repaint_after(std::time::Duration::from_millis(33));
```

For a value that should glide to a new place instead of jumping, keep a `Tween` in your struct. `canvas.ease` returns where it is now and asks for frames until it arrives:

```rust
// In your struct: bar: air_addon::Tween
let target = if self.on { 660. } else { 100. };
let width = canvas.ease(&mut self.bar, target, std::time::Duration::from_millis(250));
canvas.rect(30., 600., width, 8., 4., Color::WHITE);
```

It moves fast at first and slows down. A new target half way starts from where the value is. `Tween::default()` starts at 0, so a bar grows when it is first shown, and `Tween::new(value)` starts at rest.

## Shaders {#shaders}

For flames, plasma and other effects, write a fragment shader in GLSL ES 2.0. The graphics processor of the CGS1 computes every point, and the add-on sends only four numbers for a frame.

```glsl
// src/wave.frag
void main() {
    float t = values.x;
    gl_FragColor = vec4(0.5 + 0.5 * sin(at.x * 10.0 + t), at.y, 0.5, 1.0);
}
```

```rust
use air_addon::{Area, Shader};

// Keep it in your struct, made once.
let wave = Shader::new(include_str!("wave.frag"));
let t = (canvas.now().as_millis() % 600_000) as f32 / 1000.;
canvas.shader(&wave, Area::page(), [t, 0., 0., 0.]);
canvas.repaint_after(std::time::Duration::from_millis(33));
```

The panel declares `at`, which runs from 0 to 1 across the rectangle and down it, and `values`, so the file holds only your functions and `main`. An add-on has at most 64 shaders of 64 KB each. One frame computes up to eight different shaders and four full displays of points; a message takes the place of those over the limit.

A heavy shader is too slow for the whole display. `Shader::new(source).at_most(360)` computes it at most 360 points a side and stretches the result. The [effects example](https://github.com/dremchee/local-air/tree/main/crates/addon/examples) has a plasma over the page and a fire at this size; on a CGS1 a frame of each took about 20 ms.

The simulator runs shaders on a Mac with OpenGL. It is much faster than the monitor and accepts some code that the monitor refuses, such as `1.0 + 1`, so try every shader on the CGS1. A shader that does not compile or keeps the display busy too long is replaced by a message, and the reason goes to the log.

## Data of the monitor {#data}

| In `Data` | What it holds |
| --- | --- |
| `readings` | The sensors: key, value, text and unit |
| `values` | The settings of the add-on. Read them with `toggle` and `choice`. |
| `locale` | The language, such as `en` or `ru` |
| `time`, `date()` | The local time to the minute, when the monitor knows it |
| `weather` | City, temperature, sky, the range of today, UV and AQI, when there is a current forecast |
| `history` | The last 24 hours, a value for every 15 minutes, when the manifest has `history: true` |

The simulator takes the history from its demo data. While it shows the data of a connected monitor, the history can be empty.

## Keep data {#store}

The panel keeps the settings of the manifest. Anything else goes into the file of the add-on.

```rust
let saved = air_addon::load();
air_addon::save(&saved)?;
```

The file stays across restarts and new uploads. Write when the user changes something, not on every frame: the memory of the monitor wears with writing.

The add-on is an ordinary program, so it can also open files and network connections. Network access from an add-on has not been tried on a monitor.

## Put it on the monitor {#upload}

Connect the CGS1 by USB with [USB debugging](./install#stock-debug) on. The computer also needs the ARM target of Rust. Run this command in the folder of the add-on, so that the target is added to the Rust version of the project.

```sh
rustup target add armv7-unknown-linux-musleabihf
```

Zig is not needed. Only an add-on that uses a library with C code also needs a C compiler for this target.

If you are in **Demo**, choose **Project → Package → Connect to upload**. This only connects the monitor. Wait for confirmation, then choose **Package → Package and upload** to build and install the add-on on the CGS1.

**Package to a file** in this list works without a monitor and writes a `.addon` file into the project folder. The **Device** tab lists the add-ons of the monitor, and **Remove** takes one off together with its settings and data.

Each add-on lives in a folder of its own under `/data/.local-air/addons/`, named after the `name` of its manifest. Uploading an add-on of the same name replaces its program and keeps its settings and data. If an upload is interrupted, the installed version stays as it was, and the next upload removes what is left of the interrupted one. Another name makes another add-on. All add-ons share 48 MB of memory: their processes and the pictures the panel keeps for them. The number of add-ons is not limited. A program takes a few hundred kilobytes, so pictures are what fills the memory, at four bytes for each pixel. When the 48 MB are full, the panel stops the add-on that overflowed them and says so on its pages, and tries it again after another one is removed. The simulator does not apply this limit.

Add-ons with a home page stand one after another left of the summary, and each with a screensaver is a choice of its own in the list of screensavers.

An add-on runs with the rights of the panel. Upload only programs whose source you trust.
