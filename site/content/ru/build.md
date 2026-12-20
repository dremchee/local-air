---
title: Сборка из исходников
description: Сборка программ ARM для CGS1 и подготовка релиза.
---

# Сборка Local Air из исходников

Соберите две программы для CGS1 — сборщик показаний и приложение экрана для Mali-400. Пользователь может [установить их из браузера](./install#browser).

## Подготовьте Mac {#prepare-a-mac}

Установите Make, Rust через rustup и Zig **0.14.1**. Добавьте `zig` в PATH или задайте в переменной `ZIG` абсолютный путь к исполняемому файлу. Для полной копии репозитория понадобится Node.js 24 с npm. Прибор подключать не нужно.

Запускайте команды из каталога, где лежат `device.toml` и `rust-toolchain.toml`. Второй файл задаёт версию Rust **1.99.1**. Для первой загрузки инструментов и зависимостей понадобится интернет.

### Полная копия репозитория {#full-checkout}

Клонируйте [репозиторий Local Air](https://github.com/dremchee/local-air) и выполните команды из его корневого каталога.

```sh
rustup target add armv7-unknown-linux-musleabihf armv7-unknown-linux-gnueabihf
npm ci --prefix panel
make firmware
```

Cargo запускает Vite с отдельным каталогом вывода для каждой сборки. Из веб-проекта в приложение экрана попадают только готовые файлы `index.html`, `app.js` и `style.css`.

### Отдельный архив исходников {#standalone-source-archive}

Начните в каталоге со скачанным архивом. В его Makefile задано `CGS_WEB_PREBUILT=1`. Сборка берёт готовые файлы из `panel/dist`. Если вы не меняли веб-панель, можно обойтись без Node.js.

```sh
tar -xzf local-air-source.tar.gz
cd local-air
rustup target add armv7-unknown-linux-musleabihf armv7-unknown-linux-gnueabihf
make firmware
```

Архив содержит цель для сборки прошивки. Для пересборки веб-панели выполните `npm ci --prefix panel` и `make firmware CGS_WEB_PREBUILT=0`.

## Панель и сборщик датчиков {#renderer}

Прошивка включает одну панель для Mali-400. Она использует системную glibc и загружает `/usr/lib/libMali.so` с прибора. Сборщик датчиков собран статически с musl. Функция `device-assets` загружает графику заставок, фон графика и шрифты с CGS1. Сохраните SnowApp и штатные шрифты.

| Результат | Путь |
| --- | --- |
| Сборщик датчиков для ARM | `station/target/portable/armv7-unknown-linux-musleabihf/release/air-service` |
| Панель с Mali | `panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display` |

При новой установке по USB обе программы попадают в `/data/.local-air/appliance/` под именами из таблицы. Обновление по Wi-Fi сохраняет имена из установленного манифеста. Для установок до v0.2.5 включительно это `local-air` и `air-display`.

Эта пара нужна для [подписи обновления](./signing). Для обслуживания через терминал команда `make installer` дополнительно собирает `tools/target/release/local-air`. При её запуске нужен ADB на компьютере.

## Проверки после клонирования {#checks}

Для проверок Cargo работает без доступа к сети. Заранее загрузите зависимости каждого проекта.

```sh
sh tools/run.sh fetch
for dir in station panel crates/air-offsets crates/air-ui crates/device-assets crates/mqtt-profile; do
  cargo fetch --locked --manifest-path "$dir/Cargo.toml"
done
```

Без закрытых ресурсов экрана можно проверить код веб-панели, запустить тесты утилит и сборщика датчиков, собрать обе ARM-программы.

```sh
make web-check
make tools-check
(cd station && cargo test --offline --locked)
make firmware
```

Для полного набора проверок восстановите свои локальные шрифты и изображения в `panel/private`. Команда `make check` проверяет сценарии оболочки, запускает тесты Rust, проверяет код под ARM и веб-панель. Без каталога с ресурсами тесты панели завершатся ошибкой. Тесты GPU и сборка для Mali входят в проверку. Добавьте `STAND=1` для симуляции в Docker. Производительность на самом приборе нужно измерять отдельно.

## Разработка веб-панели {#develop-the-web-panel}

Когда локальные ресурсы на месте, запустите `make web-preview` в одном терминале. Откройте [локальный предпросмотр](http://127.0.0.1:18080). Имя пользователя и пароль — `root`. Предпросмотр использует временный профиль, имитирует показания и подтверждения на приборе.

В другом терминале выполните `make web-dev` и откройте [Vite](http://127.0.0.1:5173). Страница обновляется при правках. Запросы к `/api/` уходят на порт 18080. При выключенном предпросмотре Vite отдаёт интерфейс, но запросы к API не проходят.

Команда `make web-check` запускает Oxfmt, Oxlint и проверку типов Vue. Выполните `make web-build`, чтобы посмотреть готовые файлы в `panel/dist`.

## Подготовка архивов {#prepare-a-distribution}

- `make source` пересобирает веб-панель и упаковывает выбранные исходники, списки зависимостей, лицензионные уведомления и веб-файлы в `tools/target/local-air-source.tar.gz`. Не публикуйте резервные копии, записи и закрытые ресурсы.
- Выполните `rustup component add rust-docs` и `make package`. В `tools/target/cgs1/` появятся программы ARM, план установки WebUSB, уведомления о лицензиях и контрольные суммы.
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
