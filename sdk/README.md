# Local Air SDK

Create add-ons for the CGS1 and try them on a Mac. No device or firmware sources are needed.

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

The panel on the right sets what the device sees. A click on a name folds its group. Nothing there touches your network, files or a real CGS1.

| Tab | What it holds |
| --- | --- |
| Sensors | The value of each reading, or a warm-up, missing data, an error and a sensor that is off |
| Network | Wi-Fi signal, scan and join results, MQTT, web access with its requests, and every step of an update |
| Device | Power, battery, clock, language and a failure to save settings |
| Logs | Each load of the add-on and each problem with its file and place. A click shows a long entry in full. The list can show errors only |

Screens at the bottom opens the home screen, power menu, screen saver, first setup, screen off or USB installation. A dot marks the one on the display.

Click to tap and drag to swipe. The add-on's screens are in the home row and its settings under **Settings → Add-ons**.

When the add-on is ready, send it to a CGS1 on your network.

```sh
bin/lair check my-air
bin/lair login 192.168.1.20
bin/lair install my-air
```

See `examples/rooms` for an add-on with several settings and quick panel tiles, and `bin/lair help` for every command.
