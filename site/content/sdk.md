---
title: Add-on SDK
description: Create CGS1 screens, settings and quick control buttons, try them in a simulator on a Mac and install them over Wi-Fi.
---

<script setup>
import LcdClip from "../.vitepress/theme/LcdClip.vue"
</script>

# Create an add-on

With the SDK you can add your own screens, settings and quick control buttons to the CGS1. You write a few text files, see the result in a simulator on your Mac and send it to the monitor over Wi-Fi. You do not need the firmware sources, a compiler or a USB cable. You do not need a CGS1 either until you want to install the add-on.

<div class="screens wide">

<LcdClip clip="sdk-reload" caption="Every save of main.lua reaches the simulator at once. A mistake is reported with its line, and the last working version stays on the display." />

</div>

## Two ways to describe an add-on {#formats}

| | JSON | Lua |
| --- | --- | --- |
| What you write | A description of screens, settings and buttons | A program that builds the screens |
| Can do | Stock readings, text and icons, layouts that depend on settings | The same, plus calculations, taps, state and your own drawing |
| In the simulator | Yes | Yes |
| On a CGS1 | Yes, from version 0.2.11 | Not yet. `lair install` refuses these add-ons |

Choose JSON for an add-on you want to use on the monitor today. Lua is a preview: the simulator runs it, and support on the CGS1 is planned.

Add-ons see the five indoor readings. History data, weather, Home Assistant and other network sources are not available to them yet.

## Install the SDK {#install}

You need a Mac with Apple silicon.

1. Download `local-air-sdk-macos-arm64.tar.gz` from the newest [SDK release](https://github.com/dremchee/local-air/releases?q=sdk-v) and unpack it.
2. The SDK has no Apple developer signature, so macOS blocks a copy downloaded with a browser. If you trust the release, open a terminal beside the unpacked folder and allow it once.

   ```sh
   xattr -dr com.apple.quarantine local-air-sdk
   ```

3. Check that the tool starts.

   ```sh
   cd local-air-sdk
   bin/lair --version
   ```

The folder contains `bin/lair`, the simulator, the `examples/rooms` add-on and a short guide. Keep them together, because `lair` opens the simulator that lies beside it. To type `lair` without a path, add the `bin` folder to `PATH`. The other pages of this section assume that you did.

```sh
export PATH="$PWD/bin:$PATH"
```

This lasts until you close the terminal. Add the line to `~/.zshrc` with the full path of the folder to keep it.

## Make the first add-on {#first}

```sh
lair new my-air --name "My air"
lair dev my-air
```

`lair new` creates a project that already works. `lair dev` opens the whole CGS1 interface in a window with your add-on installed. Swipe left twice from the readings to reach its screen, past the quick controls. Its settings are under **Settings → Add-ons**.

Now change something. Open `my-air/screens/main.json` in any editor and replace `"co2"` with `"pm25"`. Save the file and the window shows the new reading.

The project is an ordinary folder.

```text
my-air/
  manifest.json       name, version and the list of parts
  screens/main.json   one screen
  settings.json       settings the owner can change
  assets/icon.svg     icon of the quick control button
```

`lair new` can start from another template.

| Template | What you get |
| --- | --- |
| `basic` | One screen, one setting and one button. Used when you name no template |
| `rooms` | A larger JSON example with settings of every type and two buttons |
| `lua` | A CO₂ gauge drawn in code, in two files |

```sh
lair new my-gauge --template lua --name "My gauge"
```

The ID becomes `home.` and the folder name, such as `home.my_air`. Use `--id` to set another one. Keep the ID the same in all versions, because the monitor recognises an update and stored settings by it.

## Continue {#next}

- [Work in the simulator](./sdk/simulator.md): change readings, imitate faults, read the log.
- [Describe an add-on in JSON](./sdk/json.md): the manifest, screens, settings and buttons.
- [Write an add-on in Lua](./sdk/lua.md): a step-by-step tutorial with drawing and taps.
- [Lua reference](./sdk/lua-api.md): every function, option and limit.
- [Check, share and install](./sdk/publish.md): `.lair` files, the CGS1 and all `lair` commands.
