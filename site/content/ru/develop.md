---
title: Свой экран
description: Как написать экран для CGS1 на Rust, посмотреть его в симуляторе и попробовать на приборе.
---

# Напишите свой экран {#screen}

Экраны входят в прошивку и написаны на Rust. Работать над ними удобно в симуляторе: он показывает весь интерфейс CGS1 в окне на Mac и запускается заново после каждого сохранения. Прибор нужен только для последней проверки.

В этом руководстве мы добавим в **Настройки** страницу с одним крупным показанием. Касание переключает её на следующее показание.

<div class="screens wide">

[![Готовая страница в симуляторе и сообщение в Logs](/screens/simulator-ru.png)](/screens/simulator-ru.png)
*Готовая страница в симуляторе и сообщение в Logs.*

</div>

## Запустите симулятор {#simulator}

Чтобы править экраны прошивки, соберите симулятор из [исходников Local Air](https://github.com/dremchee/local-air). Для этого нужны Make, Rust через rustup и Node.js 24 с npm. Zig и цели ARM понадобятся только для проверки на приборе. Из корня репозитория выполните команды.

```sh
cargo fetch --locked
npm ci --prefix panel
make emulator
```

Первые две команды подготавливают зависимости. В следующий раз достаточно `make emulator`. После сохранения изменений в коде панели симулятор пересоберётся и перезапустится. Если сборка не удалась, старое окно останется открытым, а в терминале появится ошибка. Закройте окно, чтобы остановить пересборку.

Для примера оставьте режим **Demo**. Вкладка **Sensors** позволяет менять показания, а **Logs** покажет сообщения вашего экрана. В [руководстве по симулятору](./simulator) описаны жесты, горячие клавиши, подключение по USB и работа с дополнениями.

## Добавьте страницу {#page}

Интерфейс состоит из двух частей. В `panel/src/app` хранится состояние и обрабатываются касания, а `panel/src/ui` рисует. Каждая страница — это значение `Page`. Добавьте туда свою и отведите ей последнюю плитку в меню настроек.

```rust
// panel/src/app/nav.rs
pub const MENU_PAGES: [Page; 14] = [
    // …
    Page::About,
    Page::Air,
];

pub enum Page {
    // …
    About,
    Air,
```

Название плитки берётся из каталога текстов, значок из `panel/assets`. Порядок плиток такой же, как в `MENU_PAGES`.

```rust
// panel/src/ui/menu.rs
pub(super) const MENU: [(Key, &str); nav::MENU_PAGES.len()] = [
    // …
    (Key::About, "about"),
    (Key::Air, "sensor"),
];
```

В каталоге у каждого текста одна строка на девять языков: русский, английский, немецкий, французский, испанский, португальский, итальянский, упрощённый и традиционный китайский.

```rust
// panel/src/locale/catalog.rs
Air => ["Мой экран", "My screen", "Mein Bildschirm", "Mon écran", "Mi pantalla", "O meu ecrã", "Il mio schermo", "我的屏幕", "我的螢幕"],
```

## Нарисуйте её {#draw}

Создайте файл `panel/src/ui/air.rs`. Функция рисует, только когда открыта её страница, и сообщает, нарисовала ли она что-нибудь.

```rust
// panel/src/ui/air.rs
use super::*;
use air_ui::widget::{reading::Size, Reading};

impl Egui {
    pub(super) fn air_page(&self, app: &App, p: &Painter) -> bool {
        if app.navigation.page != Page::Air {
            return false;
        }
        let locale = app.screen.prefs.locale;
        self.page_header(p, locale.text(Key::Air));

        let i = app.navigation.selected;
        let sensor = SENSORS[i];
        let units = &app.screen.prefs.units;
        let reading = &app.station.values[i];
        Reading {
            size: Size::Large,
            name: locale.text(crate::sensor::name(sensor)),
            subscript: sensor.formula().map(|(_, sub)| sub),
            // No value while the sensor warms up, is off or has failed.
            value: reading.value.map_or("--", |_| &reading.display),
            unit: units.localized_label(sensor, locale),
            active: reading.value.is_some(),
        }
        .paint(p, 30., 150.);

        if let Some(value) = reading.value {
            let (color, name) = quality::grade(KEYS[i], value, units.china);
            Reading::bar(p, Size::Large, 30., 150., color);
            let at = pos2(30., 540.);
            let font = FontId::proportional(air_ui::text::LABEL);
            p.text(at, Align2::LEFT_CENTER, locale.text(name), font, color);
        }
        true
    }
}
```

`Reading` взят из [набора элементов интерфейса](https://github.com/dremchee/local-air/tree/main/interface/ui/src/widget). Там же есть заголовки, кнопки, переключатели, списки, таблицы и столбцы графиков с других страниц. Размер экрана 720 × 720 точек, верхние 120 занимает заголовок.

Подключите файл и вызовите функцию рядом с остальными.

```rust
// panel/src/ui/mod.rs
mod air;

// In the list of pages, next to the others:
                    || self.about_page(app, p)
                    || self.air_page(app, p)
```

## Обработайте касания {#tap}

Функция `back` отвечает за стрелку в заголовке и свайп вправо, `tap` за остальную часть страницы.

```rust
// panel/src/app/nav/tap.rs, in back()
            | Page::About
            | Page::Air

// In tap(), next to Page::Units:
            Page::Air => {
                self.navigation.selected = (self.navigation.selected + 1) % crate::KEYS.len();
                air_journal::note!("shows {}", crate::KEYS[self.navigation.selected]);
            }
```

`note!` пишет во вкладку **Logs** симулятора. На приборе та же строка попадает в журнал отладки, если он включён, поэтому не записывайте туда имена сетей и пароли. `report!` дополнительно выводит строку в терминал.

Сохраните файл, откройте **Настройки** и прокрутите до плитки **Мой экран** рядом с «Об устройстве».

## Проверьте её {#check}

Посмотрите в симуляторе такие случаи.

- Показания нет или датчик прогревается.
- Значения очень маленькие и очень большие: длинные числа должны помещаться.
- Включён русский или немецкий язык: слова в них часто длиннее.

То же самое может проверить тест без окна.

```rust
// The end of panel/src/ui/air.rs
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_shows_the_next_reading() {
        let mut ui = Preview::new().unwrap();
        ui.app.navigation.page = Page::Air;
        let shown = ui.app.navigation.selected;
        for down in [true, false] {
            ui.app.input(crate::touch::Pointer::button(360., 400., down));
        }
        assert_eq!(ui.app.navigation.selected, (shown + 1) % KEYS.len());
        assert_eq!(ui.app.navigation.page, Page::Air);
    }
}
```

В `panel/src/ui/menu/tests.rs` добавьте `(Key::Air, Page::Air)` после `(Key::About, Page::About)` в список `cases`. Новая плитка занимает правую половину последнего ряда, поэтому «Дополнения» переходят на следующий ряд слева. Обновите проверку раскладки в том же файле.

```diff
-fn add_ons_share_the_last_row_with_about_only_when_listed() {
+fn listed_add_ons_start_a_new_row() {
     // …
-    assert_eq!(frame[650 * SIDE + 530], frame[650 * SIDE]);
+    assert_ne!(frame[650 * SIDE + 530], frame[650 * SIDE]);
     // …
-    assert_eq!(limit, nav::MAX_SCROLL);
+    assert_eq!(limit, nav::MAX_SCROLL + nav::ROW_HEIGHT);
     // …
-    assert_ne!(frame[650 * SIDE + 530], frame[650 * SIDE]);
+    assert_ne!(frame[650 * SIDE + 180], frame[650 * SIDE]);
     for down in [true, false] {
-        ui.app.input(Pointer::button(530., 650., down));
+        ui.app.input(Pointer::button(180., 650., down));
```

Чтобы журнал распознавал новую страницу, добавьте слово `Air` после `About` в строку `PAGES` файла `tools/telemetry/src/logs.rs`. Проверьте обработку касания, меню и список страниц.

```sh
cargo test --locked --offline -p air-display --lib -- ui::air ui::menu
cargo test --locked --offline -p telemetry every_page_of_the_panel_is_known
```

## Попробуйте на CGS1 {#device}

Для этого шага нужны Zig и цели сборки ARM из раздела [Сборка из исходников](./build#prepare-a-mac), прибор с установленным Local Air и кабель USB.

```sh
make panel
```

Прибор будет работать с вашей панелью до перезагрузки. Команда `make panel-base` сразу возвращает установленную.

Чтобы оставить свою прошивку, поставьте её [установщиком для терминала](./cli) или [подпишите обновление](./signing) своим ключом. Обновление Local Air от проекта заменяет панель целиком вместе с вашим экраном. Перед обновлением перенесите новые исходники в свою копию и соберите её заново.
