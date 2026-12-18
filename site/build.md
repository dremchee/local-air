# Сборка из исходников

Панель CGS1 на Rust использует egui, а встроенный веб-интерфейс — Vue и Vite. Сборщик датчиков и пользовательский интерфейс собираются отдельно.

## Инструменты

Для сборки на macOS понадобятся Rust через rustup, Zig 0.14.1, Node.js с npm, Make и ADB, если планируется подключение к прибору.

В полном клоне проекта установите зависимости веб-интерфейса.

```sh
npm ci --prefix panel
rustup target add armv7-unknown-linux-musleabihf
```

В архиве исходников установщика готовые веб-ресурсы уже содержатся в `panel/dist`.

## Установщик

Обычная сборка использует программный рендерер.

```sh
make installer
```

Для аппаратного ускорения Mali на совместимом CGS1 соберите панель с поддержкой GPU.

```sh
rustup target add armv7-unknown-linux-gnueabihf
make installer GPU=1
```

Файл установщика находится в `tools/target/release/local-air`. Проверьте включённые в него версии.

```sh
tools/target/release/local-air info
```

GPU-версия загружает системный драйвер Mali на CGS1 и предусматривает программный рендерер для случаев отказа GPU.

Для подготовки ZIP-архива на Mac с Apple Silicon выполните

```sh
rustup component add rust-docs
make package
```

Дальнейшие действия описаны в [инструкции установки](./install).

## Разработка веб-панели и проверки

```sh
make web-dev
make web-preview
make web-check
make check
```

Предпросмотр использует локальный тестовый профиль. Команда `make check` проверяет код Rust и веб-панель.

## Документация

Отдельный сайт документации собирается независимо от панели.

```sh
npm ci --prefix site
npm run dev --prefix site
npm run build --prefix site
npm run preview --prefix site
```

Готовые файлы VitePress находятся в `site/.vitepress/dist`. Для публикации в подкаталоге сайта задайте базовый путь при сборке, например `SITE_BASE=/local-air/ npm run build --prefix site`.
