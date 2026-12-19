---
title: Сборка из исходников
description: Как собрать USB-установщик CGS1 на Mac, запустить проверки и подготовить архивы для распространения.
---

# Сборка Local Air из исходников

Результат сборки — один установщик для компьютера с двумя ARM-программами для CGS1. Сборщик опрашивает датчики и сохраняет историю. Приложение экрана отвечает за сенсорный интерфейс и веб-панель. Посмотрите [сравнение со штатной прошивкой](./compare).

## Подготовьте Mac {#prepare-a-mac}

Установите Make, Rust через rustup и Zig **0.14.1**. Добавьте `zig` в PATH или задайте в переменной `ZIG` абсолютный путь к исполняемому файлу. Для полной копии репозитория понадобится Node.js 24 с npm. Прибор подключать не нужно. Перед [установкой по USB](./install) установите ADB.

Запускайте команды из каталога, где лежат `device.toml` и `rust-toolchain.toml`. Второй файл задаёт версию Rust **1.99.1**. Для первой загрузки инструментов и зависимостей понадобится интернет.

### Полная копия репозитория {#full-checkout}

Клонируйте [репозиторий Local Air](https://github.com/dremchee/local-qp-cgs1) и выполните команды из его корневого каталога.

```sh
rustup target add armv7-unknown-linux-musleabihf armv7-unknown-linux-gnueabihf
npm ci --prefix panel
make installer
```

Cargo запускает Vite с отдельным каталогом вывода для каждой сборки. Из веб-проекта в приложение экрана попадают только готовые файлы `index.html`, `app.js` и `style.css`.

### Отдельный архив исходников {#standalone-source-archive}

Начните в каталоге со скачанным архивом. В его Makefile задано `CGS_WEB_PREBUILT=1`. Сборка берёт готовые файлы из `panel/dist`. Если вы не меняли веб-панель, можно обойтись без Node.js.

```sh
tar -xzf local-air-source.tar.gz
cd local-air
rustup target add armv7-unknown-linux-musleabihf armv7-unknown-linux-gnueabihf
make installer
```

В архиве есть цель Make для сборки установщика. Остальные цели ниже доступны в полной копии репозитория. Чтобы включить в сборку из архива изменения в `panel/web`, выполните `npm ci --prefix panel`, затем `make installer CGS_WEB_PREBUILT=0`.

## Панель и сборщик датчиков {#renderer}

Установщик включает одну панель для Mali-400. Она использует системную glibc и загружает `/usr/lib/libMali.so` с прибора. Сборщик датчиков собран статически с musl. Функция `device-assets` загружает значки и шрифты с CGS1. Сохраните SnowApp и штатные шрифты.

| Результат | Путь |
| --- | --- |
| USB-установщик для компьютера | `tools/target/release/local-air` |
| Сборщик датчиков для ARM | `station/target/portable/armv7-unknown-linux-musleabihf/release/local-air` |
| Панель с Mali | `panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display` |

Запишите идентификаторы обеих программ из вывода `tools/target/release/local-air info`. Для [установки](./install) нужен файл для компьютера. Для [подписи обновления](./signing) нужна соответствующая пара ARM-файлов.

## Проверки после клонирования {#checks}

Для проверок Cargo работает без доступа к сети. Заранее загрузите зависимости каждого проекта.

```sh
sh tools/run.sh fetch
for dir in station panel crates/air-offsets crates/device-assets crates/mqtt-profile; do
  cargo fetch --locked --manifest-path "$dir/Cargo.toml"
done
```

Без закрытых ресурсов экрана можно проверить код веб-панели, запустить тесты утилит и сборщика датчиков, собрать обе ARM-программы.

```sh
make web-check
make tools-check
(cd station && cargo test --offline --locked)
make installer
```

Для полного набора проверок восстановите свои локальные шрифты и изображения в `panel/private`. Команда `make check` проверяет сценарии оболочки, запускает тесты Rust, проверяет код под ARM и веб-панель. Без каталога с ресурсами тесты панели завершатся ошибкой. Тесты GPU и сборка для Mali входят в проверку. Добавьте `STAND=1` для симуляции в Docker. Производительность на самом приборе нужно измерять отдельно.

## Разработка веб-панели {#develop-the-web-panel}

Когда локальные ресурсы на месте, запустите `make web-preview` в одном терминале. Откройте [локальный предпросмотр](http://127.0.0.1:18080). Имя пользователя и пароль — `root`. Предпросмотр использует временный профиль, имитирует показания и подтверждения на приборе.

В другом терминале выполните `make web-dev` и откройте [Vite](http://127.0.0.1:5173). Страница обновляется при правках. Запросы к `/api/` уходят на порт 18080. При выключенном предпросмотре Vite отдаёт интерфейс, но запросы к API не проходят.

Команда `make web-check` запускает Oxfmt, Oxlint и проверку типов Vue. Выполните `make web-build`, чтобы посмотреть готовые файлы в `panel/dist`.

## Подготовка архивов {#prepare-a-distribution}

- `make source` пересобирает веб-панель и упаковывает выбранные исходники, списки зависимостей, лицензионные уведомления и веб-файлы в `tools/target/local-air-source.tar.gz`. Не публикуйте резервные копии, записи и закрытые ресурсы.
- На Mac с Apple Silicon выполните `rustup component add rust-docs` и `make package`. Сценарий пересобирает установщик и архив исходников, создаёт `tools/target/local-air-macos-arm64.zip`, распаковывает его и сверяет `SHA256SUMS`. Нужны `zip`, `unzip` и `shasum`.
- Перед публикацией проверьте лицензионные уведомления и права на распространение.

## Сборка документации {#build-the-documentation}

У сайта на VitePress свои зависимости и каталог сборки. Тест проверяет резервное копирование через USB в браузере на имитации обмена пакетами.

```sh
npm ci --prefix site
npm test --prefix site
npm run build --prefix site
npm run preview --prefix site
```

При редактировании запускайте `npm run dev --prefix site`. Для публикации используйте содержимое `site/.vitepress/dist`. Если сайт будет в подкаталоге, выполните `SITE_BASE=/local-air/ npm run build --prefix site`. Укажите обе косые черты. Дополнительные сведения о проекте есть в [справочнике](./reference).
