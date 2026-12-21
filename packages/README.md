# Add-on sandbox

Keep add-ons you are working on here, one folder each. Git ignores everything in this folder except this file, so drafts stay on your computer.

```sh
sdk/target/release/lair new packages/my-air --name "My air"
make emulator ADDON=packages/my-air
```

`make preview` loads every add-on here next to the [Rooms example](../sdk/examples/rooms). See [EXTENSIONS.md](../EXTENSIONS.md#working-today) for the commands.
