---
title: Add-on simulator
description: Reload an add-on on every save, change sensor readings, imitate faults and read the log in the Local Air simulator.
---

[← Add-on SDK](../sdk.md)

# Work in the simulator {#window}

The simulator runs the interface of the CGS1 in a window. It draws add-ons with the same components and fonts as the monitor.

```sh
lair dev my-air
```

Without a folder name, `lair dev` opens the project in the current folder. It also opens a packed `.lair` file.

<div class="screens wide">

[![The Lua gauge in the simulator with CO₂ raised above its limit](/screens/sdk-window.png)](/screens/sdk-window.png)
*The Lua gauge in the simulator with CO₂ raised above its limit.*

</div>

Click to tap and drag to swipe. Drag an edge of the window to resize it. The CGS1 display keeps its square shape. The line at the bottom shows the last load or problem on the left and the current screen on the right.

## Reload on save {#reload}

The simulator looks for changes twice a second and loads the add-on again after each save. You do not need to restart it. If the new version has a mistake, the last working version stays on the display.

Values of the add-on's settings are kept when you close the simulator. Variables of a Lua program start over after each reload.

## Change what the monitor sees {#states}

The panel on the right controls the simulated device. Click a group name to fold it.

| Tab | What you can change |
| --- | --- |
| **Sensors** | The value of each reading. In place of **Measuring** choose a warm-up, missing data, an error or a sensor that is off |
| **Network** | Wi-Fi signal, scan and join results, MQTT, web access and the steps of an update |
| **Device** | Power, battery, clock, language and a failure to save settings |
| **Logs** | Nothing to change. It lists loads, problems and messages of your program |

**Screens** at the bottom opens the home screen, power menu, screen saver, first setup, screen off and USB installation.

Readings also have keys.

| Key | Action |
| --- | --- |
| 1 to 5 | Pick a reading |
| ↑ and ↓ | Change it |
| 0 | Take its data away or give it back |
| Esc | Return to the home screen |

Try these cases before you install an add-on.

- Every reading it shows is missing or warming up.
- Values are very low and very high, so long numbers still fit.
- The language is Russian, because its labels are often longer.
- Each of its settings has another value.

## Find a mistake {#logs}

<div class="screens wide">

[![A misspelled setting: Logs shows the file, the line and the reason](/screens/sdk-error.png)](/screens/sdk-error.png)
*A misspelled setting: Logs shows the file, the line and the reason.*

</div>

The bottom line, **Logs** and the terminal show the same problem. For JSON it names the file and the place in it, such as `settings.json /items/0/default`, where `0` is the first item. For Lua it names the line, such as `main.lua:18`.

Click a long entry in **Logs** to read it in full, or limit the list to errors. A Lua program can write there with `air.log("text")` or `print("text")`.
