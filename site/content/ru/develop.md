---
title: Свой экран
description: Как написать экран для CGS1 на Rust, посмотреть его в симуляторе и попробовать на приборе.
---

# Напишите свой экран {#screen}

Экраны входят в прошивку и написаны на Rust. Работать над ними удобно в симуляторе: он показывает весь интерфейс CGS1 в окне на Mac и запускается заново после каждого сохранения. Прибор нужен только для последней проверки.

В этом руководстве мы добавим в **Настройки** страницу с одним крупным показанием. Касание переключает её на следующее показание.

<div class="screens wide">

[![Готовая страница в симуляторе и сообщение в Logs](/screens/simulator.png)](/screens/simulator.png)
*Готовая страница в симуляторе и сообщение в Logs.*

</div>

## Запустите симулятор {#simulator}

Подготовьте [полную копию репозитория](./build#full-checkout). Для симулятора не нужны ни Zig, ни цели сборки ARM. В корне репозитория выполните команду.

```sh
make emulator
```

Первая сборка занимает несколько минут. Потом достаточно сохранить любой исходный файл, и через несколько секунд окно откроется заново с изменением. Если код не компилируется, терминал покажет ошибку, а прежнее окно останется. Чтобы закончить, закройте окно.

Щелчок заменяет касание, перетаскивание заменяет свайп. Размер окна меняется за край. Панель справа управляет имитацией прибора.

| Вкладка | Что она делает |
| --- | --- |
| **Sensors** | Меняет показание или показывает прогрев, нет данных, ошибку и выключенный датчик |
| **Network** | Меняет Wi-Fi, MQTT, веб-доступ и этапы обновления |
| **Device** | Меняет питание, батарею, часы, язык и ошибку сохранения настроек |
| **Logs** | Показывает сообщения из кода |

Список **Screens** внизу открывает главный экран, меню питания, заставку, первую настройку, выключенный экран и установку по USB. Показания можно менять и с клавиатуры.

| Клавиша | Действие |
| --- | --- |
| от 1 до 5 | Выбрать показание |
| ↑ и ↓ | Изменить его |
| 0 | Убрать данные или вернуть их |
| Esc | Вернуться на главный экран |

## Добавьте страницу {#page}

Интерфейс состоит из двух частей. В `panel/src/app` хранится состояние и обрабатываются касания, а `panel/src/ui` рисует. Каждая страница — это значение `Page`. Добавьте туда свою и отведите ей последнюю плитку в меню настроек.

```rust
// panel/src/app/nav.rs
pub const MENU_PAGES: [Page; 16] = [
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
pub(super) const MENU: [(Key, &str); 16] = [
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

`Reading` взят из [набора элементов интерфейса](https://github.com/dremchee/local-air/tree/main/interface/air-ui/src/widget). Там же есть заголовки, кнопки, переключатели, списки, таблицы и столбцы графиков с других страниц. Размер экрана 720 × 720 точек, верхние 120 занимает заголовок.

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

Сохраните файл, откройте **Настройки** и прокрутите до последней плитки.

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

У меню есть свой тест. Добавьте `(Key::Air, Page::Air)` в список `cases` в `panel/src/ui/menu.rs` и запустите оба.

```sh
cargo xtask test air-display ui::air
cargo xtask test air-display ui::menu
```

## Попробуйте на CGS1 {#device}

Для этого шага нужны Zig и цели сборки ARM из раздела [Сборка из исходников](./build#prepare-a-mac), прибор с установленным Local Air и кабель USB.

```sh
make panel
```

Прибор будет работать с вашей панелью до перезагрузки. Команда `make panel-base` сразу возвращает установленную.

Чтобы оставить свою прошивку, поставьте её [установщиком для терминала](./cli) или [подпишите обновление](./signing) своим ключом. Обновление Local Air от проекта заменяет панель целиком вместе с вашим экраном. Перед обновлением перенесите новые исходники в свою копию и соберите её заново.
