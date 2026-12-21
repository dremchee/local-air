# Qingping CGS1

Local Air is a Rust replacement for the stock CGS1 firmware. See [README.md](README.md) for the device and project goals and [PLAN.md](PLAN.md) for open tasks.

Read the [coding guidelines](RULES.md) before changing any code and follow them as you work.

## Projects and checks

`station`, `panel`, `tools`, `sdk` and `crates/*` are separate Cargo projects. Before committing, run `make check` from the repository root. It tests all projects, builds for ARM and checks the web code. Run `make check STAND=1` to include the Docker test environment. You can also run the tests separately.

- In `station`, run `cargo test --offline --locked`.
- In `panel`, run `cargo test --offline --locked`. This requires the `panel/private` directory, which Git does not track.
- For `tools`, run `sh tools/run.sh test` from the repository root.
- In `sdk`, run `cargo test --offline --locked`.

The code in `panel/src/device/panel` builds only on Linux, so tests on a Mac skip it. After changing it, check the ARM build from the `panel` directory.

```sh
sh scripts/arm-cargo.sh check --offline --locked --features device-assets --all-targets
```

ARM builds require Zig. See [README.md](README.md) for details.

Keep a short list of open tasks in [PLAN.md](PLAN.md). Record test results in the relevant component documentation as a short summary of what was verified and how to repeat it. Keep dated session logs, process IDs, build hashes and free-space figures out of the documentation: they belong in commit messages. The documentation should show what Local Air does and how it differs from the stock firmware. [docs/HISTORY.md](docs/HISTORY.md) lists tasks completed before December 17.

Write documentation, code comments and commit messages in English. Keep `README.ru.md` in sync with `README.md` and the Russian pages in `site/content/ru/` in sync with the English pages in `site/content/`.
