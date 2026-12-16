# Qingping CGS1 — полезные ссылки

Наш прибор — Air Monitor первого поколения, CGS1 первой ревизии, Linux, штатная прошивка `4.1.8_0287`. [План проекта](PLAN.md).

## Плата и Bluetooth

- [Проверка нашего CGS1 через ADB](station/docs/BLUETOOTH.md) — назначения UART, статус Bluetooth и результат попытки запуска.
- [Разборка CGS1 и фотографии платы P12](https://wiki.liutyi.info/display/CO2/Qingping%2BCGS1%2Binside) · [Распиновка RTL8723DS-CG](https://datasheet.lcsc.com/datasheet/pdf/c494e1c39d5f0a62747ce0c16bf5d494.pdf?productCode=C2762334#page=13).

## MQTT и Home Assistant на CGS1

**В автономном режиме** брокер задаётся на приборе через «Настройки → Частное облако → Локальный MQTT». См. [редактор на экране](panel/README.md#локальный-mqtt), [профиль local-air](station/docs/NETWORK.md#профиль-mqtt) и [Home Assistant Discovery](station/docs/MQTT.md). Аккаунт Qingping для этого не нужен.

**Для штатной прошивки** полезны три источника.

- [dentra — локальный MQTT на CGS1, на русском](https://dentra.github.io/qingping-mqtt/). Первичная привязка через Qingping IoT и Private Access Config, пример JSON с версии `4.1.8_0267`, топики `qingping/<MAC>/up` и `qingping/<MAC>/down`, настройка датчиков и интервала обновления в Home Assistant.
- [GreyEarl — включение MQTT на CGS1](https://github.com/mash2k3/qingping_cgs1/blob/main/enableMQTT.md). Описаны обращение в поддержку и самостоятельная настройка через портал Qingping. Для второго способа автор указывает минимум `4.1.8_0267`. На нашем приборе с `4.1.8_0287` этот сценарий по инструкции не проверяли.
- [mash2k3/qingping_cgs1](https://github.com/mash2k3/qingping_cgs1). Интеграция для Home Assistant через HACS. Обнаруживает публикации в `qingping/#`. Полезна для сравнения датчиков, единиц TVOC и поправок. В [режиме Qingping](station/docs/MQTT.md#формат-qingping) служба отправляет текущие показания в штатную тему. В режиме `local-air` используются свои темы и собственный Discovery.

## Интерфейс и настройки CGS1

[Qingping Air Monitor Reading and Menu Walk Through — Amazon Live](https://www.amazon.com/live/video/057e4673119945068cfeb3c9ea95925c). Для сравнения с [экранами air-display](panel/README.md) смотреть на прибор справа. Версия прошивки в просмотренных кадрах не указана.

| Время | Что видно на приборе |
| --- | --- |
| 00:19 | Главный экран PM2.5, цветные полосы, обратный отсчёт прогрева TVOC |
| 02:11 | Раздел Automation со списком платформ |
| 02:35 | Меню Settings в две колонки, расположение кнопки возврата |
| 03:11 | Выбор заставки, задержка запуска и кнопка предпросмотра |
| 03:24 | Перекидные часы с погодой, датой и показаниями в нижней строке |

- [Liudon — собственная страница в SnowApp](https://liudon.com/posts/qingping-cgs1-custom-qml-page/) (на китайском). Автор работал с CGS1 на **4.1.8_0287**. Разобраны ресурсы QML, главный экран и переключение страниц.
- [Liudon — экран с данными из JSON](https://liudon.com/posts/qingping-cgs1-ai-quota-display/) (на китайском). Пример внешней QML-страницы с данными, которые собирает Mac.

- [Исходники Liudon](https://github.com/liudon/qingping-cgs1-ai-quota-display) и [сравнение с нашим проектом](panel/docs/LIUDON.md). Как устроены загрузка страницы, обновление карточек и обработка устаревших данных.

## Nothing UI

[Nothing Playground · Essential Apps](https://playground.nothing.tech/apps) — каталог виджетов сообщества. Ориентиры для будущего интерфейса CGS1 в стиле Nothing UI.

- [Air Quality · Ashutosh](https://playground.nothing.tech/detail/app/ITpaw5PJKZ50JbPy) — уровень на фоне зависит от качества воздуха. Для CGS1 можно связать индикатор с оценкой выбранного датчика.
- [Japanese Theme Clock · Rakshit](https://playground.nothing.tech/detail/app/rQekEc8aEAruoQVq) — точечные цифры и смена палитры по времени суток. Пример для заставки.
- [Dot matrix animation · RAJARAJAN](https://playground.nothing.tech/detail/app/HGxn7jNl8LVDXUpu) — пример точечной графики для календаря и коротких переходов.

## Другие модели для сравнения

- **CGS2** · [Hackaday — локальный MQTT на Air Monitor 2](https://hackaday.com/2026/01/04/modifying-a-qingping-air-quality-monitor-for-local-mqtt-access/). Материал про Android и QingSnow2. Применимость правок `settings.ini` к SnowApp на CGS1 не подтверждена.
- **CGDN1** · [noxend/qingping-cgdn1](https://github.com/noxend/qingping-cgdn1). Прошивка для Air Monitor Lite на ESP32. Для нашего проекта интересны [экраны как плагины WebAssembly](https://github.com/noxend/qingping-cgdn1/blob/main/plugins/README.md), [веб-интерфейс](https://github.com/noxend/qingping-cgdn1/blob/main/web/README.md) и [подписанные обновления с откатом](https://github.com/noxend/qingping-cgdn1/blob/main/firmware/README.md).
