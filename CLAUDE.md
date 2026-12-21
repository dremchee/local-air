# Qingping CGS1

Local Air is a Rust replacement for the stock CGS1 firmware. See [README.md](README.md) for the device and project goals and [PLAN.md](PLAN.md) for open tasks.

Read the [coding guidelines](RULES.md) before changing any code and follow them as you work.

Use [ARCHITECTURE.md](ARCHITECTURE.md) for component boundaries and [docs/ARCHITECTURE-MIGRATION.md](docs/ARCHITECTURE-MIGRATION.md) for migration tasks, dependencies, and acceptance criteria.

## Projects and checks

All Rust packages share the root Cargo workspace, `Cargo.lock` and `target/`. During development, check the changed package and run the relevant tests. For example:

```sh
cargo xtask check air-display
cargo test --locked --offline -p air-display --lib ui::settings
cargo xtask test air-service history::
```

Run `make check` for the full host suite when changes span packages, and `make check-all` for host and ARM checks before a release. The host suite uses nextest when available and runs doctests separately. `make check-all STAND=1` also runs Docker simulation. For Linux-specific device code, run `cargo xtask arm-check`. Build firmware with `make firmware` when testing or preparing installable binaries.

ARM builds require Zig. See [README.md](README.md) for details.

Keep a short list of open tasks in [PLAN.md](PLAN.md). Record test results in the relevant component documentation as a short summary of what was verified and how to repeat it. Keep dated session logs, process IDs, build hashes and free-space figures out of the documentation: they belong in commit messages. The documentation should show what Local Air does and how it differs from the stock firmware. [docs/HISTORY.md](docs/HISTORY.md) lists tasks completed before December 17.

Write documentation, code comments and commit messages in English. Keep `README.ru.md` in sync with `README.md` and the Russian pages in `site/content/ru/` in sync with the English pages in `site/content/`.
