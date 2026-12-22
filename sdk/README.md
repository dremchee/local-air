# Local Air SDK

Create add-ons for the CGS1 and try them on a Mac. No device or firmware sources are needed. The [website](https://dremchee.github.io/local-air/sdk) has a step-by-step guide with pictures and a full Lua reference.

The SDK is the file `local-air-sdk-macos-arm64.tar.gz` of each [release](https://github.com/dremchee/local-air/releases/latest), starting with 0.2.11. It is for a Mac with Apple silicon. It has no Apple developer signature, so macOS blocks a copy downloaded with a browser. If you trust where it came from, allow the unpacked folder once:

```sh
xattr -dr com.apple.quarantine local-air-sdk
```

```sh
bin/lair new my-air --name "My air"
bin/lair dev my-air
```

`lair dev` opens the whole CGS1 interface in a window with your add-on installed. Save a file in `my-air` and the window loads it again. The line at the bottom of the window shows the last load or the last problem with its file, and the screen on the display. Click it to open the log. Problems are printed in the terminal too. Drag an edge to resize the window: the display stays square.

| Key | Action |
| --- | --- |
| 1 to 5 | Pick a reading |
| ↑ and ↓ | Change it |
| 0 | Take its data away or give it back |
| Esc | Return to the home screen |

The panel on the right sets what the device sees. A click on a name folds its group. These states are made up: only the install button under Logs reaches a real CGS1.

| Tab | What it holds |
| --- | --- |
| Sensors | The value of each reading, or a warm-up, missing data, an error and a sensor that is off |
| Network | Wi-Fi signal, scan and join results, MQTT, web access with its requests, and every step of an update |
| Device | Power, battery, clock, language and a failure to save settings |
| Logs | Each load of the add-on and each problem with its file and place. A click shows a long entry in full. The list can show errors only. **Install on a CGS1** is under it |

Screens at the bottom opens the home screen, power menu, screen saver, first setup, screen off or USB installation. A dot marks the one on the display.

Click to tap and drag to swipe. The add-on's screens are in the home row and its settings under **Settings → Add-ons**.

## Write the screen in Lua

The `lua` template is two files, `manifest.json` and `main.lua`. The code builds the screen from the same components and can draw its own.

```sh
bin/lair new my-gauge --template lua --name "My gauge"
bin/lair dev my-gauge
```

A CGS1 does not run Lua yet, so these add-ons work only in the simulator and `lair install` refuses them.

A broken edit leaves the last working version on the display. The status bar and Logs show the error with its line, such as `Load failed, main.lua:19`. `air.log("text")` and `print` write to Logs too. `lair check` runs every screen with sample readings and then without any, so a forgotten missing value is found before the window opens.

| In `main.lua` | What it does |
| --- | --- |
| `air.screen(id, { title, view, tap, show, hide })` | A screen. `view(ctx)` returns a component. The other handlers are optional |
| `air.settings { id = ui.number { ... } }` | Settings on the add-on's page: `ui.toggle`, `ui.choice`, `ui.number`, `ui.time`, `ui.textInput` |
| `air.quick(id, { kind, screen or setting, icon })` | A quick panel tile that opens a screen or switches a toggle |
| `air.on("sensor.co2", fn)`, `air.on("setting.limit", fn)` | `fn(ctx, event)` with `event.previous` and `event.current`, while the add-on is on the display |
| `air.open(id)`, `air.back()`, `air.openHistory("co2", "24h")` | Navigation, from handlers only |
| `ui.column`, `ui.row`, `ui.grid`, `ui.text`, `ui.reading`, `ui.icon` | Stock components |
| `ui.canvas { width, height, draw }` | A drawing. `draw(c, ctx)` calls `c:clear`, `c:line`, `c:arc`, `c:rect`, `c:circle`, `c:text`, `c:icon` and `c:hit` for a tap target |

`ctx.sensors.co2` has `status`, `unit` and, while the status is `ok`, `value`. The manifest lists the sensors in `permissions.sensors`. `ctx.settings`, `ctx.locale` and `ctx.clock` hold the rest. Only `require("air")` works: there are no files, network or system functions. A callback that runs too long or takes too much memory ends with an error.

## Install on a CGS1

When the add-on is ready, send it to a CGS1 on your network.

```sh
bin/lair check my-air
bin/lair login 192.168.1.20
bin/lair install my-air
```

After the login, the simulator can do it too. Click **Install on a CGS1** under Logs, then click again to confirm the address it shows. It installs the files as they are saved now, replacing the installed version, and Logs shows the result. `bin/lair host` prints the same address.

To share it, pack it into one file.

```sh
bin/lair pack my-air
```

This checks the add-on and writes a file such as `home.my_air-0.1.0.lair` with only the files it uses, then names the ones it left out. The owner installs it on the **Add-ons** page of the web panel, also from a phone, or with `bin/lair install FILE.lair`. `lair dev` and `lair check` open the file too. It is an ordinary ZIP archive, without a signature. Firmware updates also end in `.lair`, but neither can be installed in place of the other.

See `examples/rooms` for an add-on with several settings and quick panel tiles, and `bin/lair help` for every command.
