---
title: Check, share and install an add-on
description: Check an add-on, pack it into a .lair file, install it on a CGS1 over Wi-Fi and look up every lair command.
---

[← Add-on SDK](../sdk.md)

# Check, share and install {#check}

Check the project before you pass it on.

```sh
lair check my-air
```

```text
home.my_air 0.1.0 is ready: 1 screen, 1 setting, 1 quick panel tile.
```

If something is wrong, `lair` lists every problem with its file and place.

```text
settings.json /items/0/default: true or false is expected (bad_type)
```

For scripts and AI agents, `lair check my-air --json` prints the same result as JSON. The exit code is 0 for a valid add-on, 1 for problems in it and 2 for a wrong command. The CGS1 repeats the check during installation and also makes sure that its fonts have every character and that every icon can be drawn.

## Pack it into one file {#pack}

```sh
lair pack my-air
```

This creates a file such as `home.my_air-0.1.0.lair` in the current folder and lists the files of the project it left out, because the add-on does not use them. Raise `version` in `manifest.json` before you share a new version.

You can send the file to anyone with Local Air 0.2.11 or newer. They install it in the [web panel](../web.md#addons), also from a phone.

::: warning Add-on files are not signed
A `.lair` add-on is an ordinary ZIP archive and does not prove who made it. Install add-ons from people you trust. Firmware updates use the same extension but are signed, and neither can be installed in place of the other.
:::

## Install from the computer {#install-device}

Turn on [web access](../web.md) on the CGS1 and connect the Mac to the same network. Sign in once with the address shown on the monitor and the password of its web panel.

```sh
lair login 192.168.1.20
lair install my-air
```

`lair` stores the session, not the password, and it lasts as long as a session in a browser. The add-on appears without a restart. If the monitor rejects a file, the version installed before stays in place.

You can also install from the simulator. Open **Logs**, click **Install on a CGS1** and click again to confirm the address. This sends the files as they are saved at that moment.

```sh
lair list
lair remove home.my_air
```

`lair remove` deletes the add-on without asking. The values of its settings stay on the monitor for the next installation. [Backups](../backup.md) do not include add-ons, so keep the project or its `.lair` file.

## All commands {#commands}

| Command | What it does |
| --- | --- |
| `lair new DIR` | Creates a project. `--template basic`, `lua` or `rooms`, `--name`, `--id` |
| `lair dev [DIR]` | Opens a project in the simulator |
| `lair check [DIR]` | Finds problems. `--json` for scripts |
| `lair pack [DIR]` | Creates a `.lair` file. `--output FILE.lair` sets its name |
| `lair login ADDRESS` | Signs in to a CGS1 |
| `lair install [DIR]` | Checks and installs an add-on |
| `lair list` | Lists installed add-ons and those that failed to load |
| `lair remove NAME` | Removes an add-on by its name in `lair list` |
| `lair host` | Prints the address `lair install` would use |
| `lair logout` | Ends the session |
| `lair help` | Prints this list |

Without `DIR` a command uses the current folder. `dev`, `check` and `install` also take a `.lair` file. With several monitors, choose one with `--host ADDRESS`. A script can pass the web password to `lair login` in the `LAIR_PASSWORD` environment variable.

## If something does not work {#problems}

| Problem | What to do |
| --- | --- |
| macOS does not open `lair` or the simulator | [Allow the SDK folder](../sdk.md#install) with the `xattr` command |
| `the CGS1 does not run Lua add-ons yet` | Install a [JSON add-on](./json.md). Lua works in the simulator |
| `lair login` cannot reach the monitor | Check that web access is on, the address is right and both devices are in one network |
| `lair install` asks you to sign in again | The session ended. Run `lair login` again |
| The add-on is installed, but its screen is not in the home row | Open **Settings → Add-ons → Home screens** on the monitor. The row holds up to six add-on screens |
| The Add-ons page shows the add-on dimmed | It failed to load. The **Add-ons** page of the web panel lists the reasons |
