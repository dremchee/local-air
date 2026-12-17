# Qingping CGS1

Замена штатной прошивки CGS1 на Rust. Устройство и цели описаны в [README.md](README.md), открытые задачи — в [PLAN.md](PLAN.md).

Правила кода собраны в [RULES.md](RULES.md). Перед изменением кода прочитайте его и соблюдайте.

## Проекты и проверки

`station`, `panel`, `tools` и `crates/*` — отдельные проекты Cargo. Тесты запускаются в каждом из них отдельно:

- `station`: `cargo test --offline --locked`
- `panel`: `cargo test --offline --locked`. Нужен каталог `panel/private`, он не хранится в git.
- `tools`: `sh tools/run.sh test` из корня репозитория.

Код в `panel/src/device/panel` собирается только под Linux, тесты на Mac его не компилируют. После изменений в нём проверьте сборку для ARM из каталога `panel`:

```sh
sh scripts/arm-cargo.sh check --offline --locked --features device-assets --all-targets
```

Для сборки под ARM нужен Zig, подробнее в [README.md](README.md).

Документация пишется на русском, комментарии в коде и сообщения коммитов — на английском.
