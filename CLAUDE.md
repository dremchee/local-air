# Qingping CGS1

Замена штатной прошивки CGS1 на Rust. Устройство и цели описаны в [README.md](README.md), открытые задачи — в [PLAN.md](PLAN.md).

Правила кода собраны в [RULES.md](RULES.md). Перед изменением кода прочитайте его и соблюдайте.

## Проекты и проверки

`station`, `panel`, `tools` и `crates/*` — отдельные проекты Cargo. Перед коммитом запустите из корня `make check`: тесты всех проектов, сборка под ARM и проверка веб-кода. `make check STAND=1` добавляет проверку стенда в Docker. По отдельности тесты запускаются так:

- `station`: `cargo test --offline --locked`
- `panel`: `cargo test --offline --locked`. Нужен каталог `panel/private`, он не хранится в git.
- `tools`: `sh tools/run.sh test` из корня репозитория.

Код в `panel/src/device/panel` собирается только под Linux, тесты на Mac его не компилируют. После изменений в нём проверьте сборку для ARM из каталога `panel`:

```sh
sh scripts/arm-cargo.sh check --offline --locked --features device-assets --all-targets
```

Для сборки под ARM нужен Zig, подробнее в [README.md](README.md).

Открытые задачи держите в [PLAN.md](PLAN.md) коротким списком. Подробности проверок записывайте в документы разделов, а не в план. Выполненные пункты до 17 декабря лежат в [docs/HISTORY.md](docs/HISTORY.md).

Документация пишется на русском, комментарии в коде и сообщения коммитов — на английском.
