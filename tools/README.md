# Инструменты CGS1 для Mac

Все команды ниже выполняются из корня проекта. Для запуска нужны Rust с Cargo и оболочка sh. Пять пакетов используют общий [Cargo.lock](Cargo.lock) и каталог сборки в tools/target. Сборки для ARM по-прежнему выполняются отдельно в [panel](../panel/README.md) и [station](../station/README.md).

## Первый запуск

При первом запуске с пустым кэшем Cargo выполните команду загрузки зависимостей. В дальнейшем сборка утилит работает офлайн.

~~~sh
sh tools/run.sh fetch
make paths
make tools-check
~~~

Проверки работают без подключения к CGS1. Для проверки отдельного пакета и фильтрации по имени теста можно использовать, например, следующие команды.

~~~sh
sh tools/run.sh test appliance staging
sh tools/run.sh test telemetry history
sh tools/run.sh test forecast
cargo clippy --manifest-path tools/Cargo.toml --workspace --all-targets --locked --offline -- -D warnings
~~~

## Как найти команду

Используйте форму **sh tools/run.sh КОМАНДА АРГУМЕНТЫ**. Из каталогов panel и station запускайте **sh ../tools/run.sh**. Относительные пути в аргументах отсчитываются от текущего каталога. Для команд с USB требуется adb.

| Задача | Команды | Реализация |
| --- | --- | --- |
| Вывести пути, проверить метку бинарного файла, подставить пути в шаблон | paths show, paths ROOT, paths check, paths render | [device-paths](../crates/device-paths/src/bin/paths.rs) |
| Состояние, проверка, установка, переключение панели и откат | appliance, appliance-panel, appliance-promote, appliance-upgrade | [appliance](appliance/src/main.rs) |
| Журнал, память, история, измерения и контроль загрузки | appliance-logs, appliance-metrics, appliance-history, measure-appliance, measure-scanout, boot-check, boot-trial | [telemetry](telemetry/src/main.rs) |
| Датчики, сравнение с оригинальной прошивкой, питание, возврат экрана | compare-live, check-compare-live, check-battery, check-pm25-guard, check-shutdown, check-display-return | [diagnostics](diagnostics/src/main.rs) |
| Проверки MQTT, Home Assistant и потери сети | check-mqtt, check-stream, check-offline, ha-probe | [diagnostics/mqtt](diagnostics/src/mqtt/mod.rs) |
| Подготовка ресурсов, проверка записи экрана и сравнение кадров | assets, preview-resets, compare-screen, check-panel, compare-arm | [display](display/src/main.rs) |
| Прогноз, поиск города и проверка рендеринга | weather, serve-device, check-forecast | [forecast](forecast/src/main.rs) |

**check-panel** проверяет запись с базой SQLite и журналом экрана. **check-forecast** принимает путь к исполняемому файлу панели и проверяет прогноз на тестовых данных через локальный HTTP-сервер.

Для регулярной работы используйте [команды make](../Makefile). Перед записью на устройство см. [инструкцию по установке и откату](../station/docs/APPLIANCE.md) и [порядок пробной загрузки](../station/docs/BOOT.md). Настройка [путей устройства](../README.md#пути-на-cgs1) общая для инструментов и обеих программ на приборе.

[Проверки с MQTT и Home Assistant](../station/docs/MQTT.md) в Docker запускаются отдельно. Для проверки сохранённого JSON без запуска контейнеров используйте **sh tools/run.sh ha-probe on < states.json**. Режимы on, off и observe описывают ожидаемые показания симулятора или записи.

## Проверка истории после загрузки той же пары

Перед штатным выключением сохраните снимок на Mac. Дождитесь хотя бы одной четверти в истории. Оставьте настройки без изменений до конца проверки.

~~~sh
snapshot="restart-$(date +%Y%m%d-%H%M%S).json"
sh tools/run.sh appliance-history --before-restart "$snapshot"
~~~

После запуска прибора и появления показаний выполните в той же оболочке первую команду. Для второй дождитесь новой четверти после загрузки. В последней точке должно быть хотя бы одно измерение. Нулевое значение учитывается, а строка из одних пропусков сохраняется в истории, но не подтверждает возобновление измерений.

~~~sh
sh tools/run.sh appliance-history --startup "$snapshot"
sh tools/run.sh appliance-history --after "$snapshot"
~~~

Команды не управляют питанием. Новый идентификатор загрузки подтверждает перезапуск. Полное выключение нужно наблюдать отдельно.

Проверка сверяет манифест и launcher установленной пары, закреплённый автозапуск, базовую панель, часы RK816 и доверенное время станции, PM2.5, прогрев и базовый уровень TVOC, сохранённые четверти и данные API с SQLite. Для настроек экрана, погоды и MQTT в снимок попадают только контрольные суммы файлов. Учитывается и прежний адрес погоды в `forecast.addr`. Храните снимок локально, в нём есть история измерений.

Обе команды распознают вид снимка автоматически. Для [обновления пары](../station/docs/STATION.md#сохранность-истории-при-обновлении) используйте прежний режим `--before FILE --bundle DIR`.

### Проверка перехода с пробной панели на постоянную

Если `make status` показывает `next=promotion`, а проверенная панель ещё работает из ОЗУ, укажите её локальный ARM-файл при создании снимка. Команда ничего не назначает на загрузку.

~~~sh
snapshot="promotion-$(date +%Y%m%d-%H%M%S).json"
sh tools/run.sh appliance-history --before-restart "$snapshot" \
  --display panel/target/portable/armv7-unknown-linux-musleabihf/release/air-display
~~~

До выключения должны совпасть контрольные суммы панели на компьютере, запущенной панели и файла в `next`. После загрузки выполните те же `--startup` и `--after`, что и выше. Проверка потребует, чтобы назначенный комплект стал основным, прежний сохранился в `previous`, настройки и история остались целыми. Снимок для обычного перезапуска без `--display` по-прежнему требует неизменной основной версии.
