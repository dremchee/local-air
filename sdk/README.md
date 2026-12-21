# Local Air SDK

Create add-ons for the CGS1 and try them on a Mac. No device or firmware sources are needed.

```sh
bin/lair new my-air --name "My air"
bin/lair dev my-air
```

`lair dev` opens the whole CGS1 interface in a window with your add-on installed. Save a file in `my-air` and the window loads it again. Problems are printed in the terminal.

| Key | Action |
| --- | --- |
| 1 to 5 | Pick a reading |
| ↑ and ↓ | Change it |
| 0 | Take its data away or give it back |
| Esc | Return to the home screen |

The panel on the right sets what the device sees. Nothing there touches your network, files or a real CGS1.

| Section | What it changes |
| --- | --- |
| Sensors | The value of each reading, or a warm-up, missing data, an error and a sensor that is off |
| Network | Wi-Fi signal, scan and join results, MQTT, web access with its requests, and every step of an update |
| Device | Power, battery, clock, language and a failure to save settings |
| Show | The home screen, screen saver, screen off, power button, first setup and USB installation |

Click to tap and drag to swipe. The add-on's screens are in the home row and its settings under **Settings → Add-ons**.

When the add-on is ready, send it to a CGS1 on your network.

```sh
bin/lair check my-air
bin/lair login 192.168.1.20
bin/lair install my-air
```

See `examples/rooms` for an add-on with several settings and quick panel tiles, and `bin/lair help` for every command.
