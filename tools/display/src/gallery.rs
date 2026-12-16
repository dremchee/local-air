const PAGES: &[(&str, &str)] = &[
    ("ScreenPage", "Экран · ручная яркость"),
    ("ScreenPage-auto", "Экран · автояркость"),
    ("LightAdjust", "Быстрая панель · ручная яркость"),
    ("LightAdjust-auto", "Быстрая панель · автояркость"),
    ("ScreenSaverPage", "Заставка"),
    ("ScreenAutoOffPage", "Автовыключение экрана"),
    ("Adapter", "Питание от сети"),
    ("Battery", "Питание от батареи"),
    ("Night", "Ночной режим"),
];
const SYSTEM: &[(&str, &str)] = &[
    ("BatteryPage-off", "Заряд в процентах · выкл"),
    ("BatteryPage", "Заряд в процентах · вкл"),
    ("DateTimePage-auto", "Дата и время · автоматически"),
    ("DateTimePage", "Дата и время · вручную"),
    ("TimeZoneSelector", "Часовой пояс"),
    ("DateSelector", "Выбор даты"),
    ("TimeSelector", "Выбор времени · 24 ч"),
    ("TimeSelector-12", "Выбор времени · 12 ч"),
    ("PowerOffPage", "Выключение"),
    ("WatingShutdown", "Ожидание выключения"),
];
const SAVERS: &[(&str, &str)] = &[
    ("FlipClockPage-gl", "Перекидные часы"),
    ("FlipClockWithReadingsPage-mg-gl", "С показаниями · мг/м³"),
    ("AnalogClockPage-mg-gl", "Стрелочные · мг/м³"),
    ("FlipClockWithReadingsPage-gl", "С показаниями · ppb"),
    ("AnalogClockPage-gl", "Стрелочные · ppb"),
];
const CASES: &[(u64,&str,&str)] = &[
    (1000, "Подтверждение", "Сбор продолжается, пока открыт диалог."),
    (12000, "Отмена", "Отмена обоих действий сохраняет показания."),
    (282200, "Тайм-аут", "Время ожидания ответа CO₂ истекло. Общий отсчёт ещё идёт."),
    (330000, "Возврат CO₂", "Датчик снова выдаёт показания. Тайм-аут последней попытки остаётся виден."),
    (596300, "Отказ", "При второй попытке датчик CO₂ вернул отрицательный ответ. TVOC проходит свою инициализацию."),
    (900000, "Оба датчика", "Идёт третья попытка CO₂. В эту четверть часа сохраняются только PM2.5, температура и влажность."),
    (960000, "Ответ CO₂", "Все три ответа CO₂ прошли проверку. Появилось свежее показание."),
    (14800000, "Ошибка TVOC", "Отсчёт закончился. До следующей попытки сохранить базовый уровень остаётся час."),
    (18400000, "Повтор TVOC", "Повторная попытка прошла успешно. Оба датчика снова передают данные."),
];
use crate::root;
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn image(dir: &Path, name: &str) -> Result<String> {
    let path = dir.join(format!("{name}.png"));
    let data = fs::read(&path)?;
    ensure!(
        data.starts_with(b"\x89PNG\r\n\x1a\n")
            && data.get(16..24) == Some(&[0, 0, 2, 208, 0, 0, 2, 208]),
        "invalid 720px preview {}",
        path.display()
    );
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(data)))
}
pub fn compare(reference: &Path, arm: &Path, out: &Path) -> Result<()> {
    let mut html = include_str!("compare.html").to_owned();
    let pages = if reference.join("FlipClockPage-gl.png").is_file() {
        html=html.replace("CGS1 · Экран","CGS1 · Часы").replace("Время и заряд могут отличаться. На вкладках питания Qt 5 оставляет чёрные углы в программном режиме.","Тестовое время 18:41:25, 15 декабря. Город и погода не заданы. Слева Qt 5 OpenGL, справа программная отрисовка на ARMv7.");
        SAVERS
    } else if reference.join("BatteryPage.png").is_file() {
        SYSTEM
    } else {
        PAGES
    };
    let mut rows = vec![];
    for &(key, title) in pages {
        rows.push((title, image(reference, key)?, image(arm, key)?));
    }
    fs::write(
        out,
        html.replace("__PAGES__", &serde_json::to_string(&rows)?),
    )?;
    println!("{}", out.display());
    Ok(())
}
pub fn resets() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("state.json");
    let mut html = include_str!("resets.html").to_owned();
    let mut nav = String::new();
    let mut screens = String::new();
    for (i, &(at, title, note)) in CASES.iter().enumerate() {
        let result = Command::new(root().join("station/target/release/local-air"))
            .args([
                "--simulate",
                "--scenario",
                "reset",
                "--at-ms",
                &at.to_string(),
            ])
            .output()?;
        ensure!(result.status.success(), "simulation failed");
        let snapshot: Value = serde_json::from_slice(&result.stdout)?;
        ensure!(
            snapshot["simulated"] == true
                && snapshot["scenario"] == "reset"
                && snapshot["now_ms"] == at,
            "unexpected simulation snapshot"
        );
        fs::write(&path, &result.stdout)?;
        let dest = folder.path().join(at.to_string());
        ensure!(
            Command::new(root().join("panel/target/release/air-display"))
                .arg("--reset-preview")
                .arg(&path)
                .arg(&dest)
                .status()?
                .success(),
            "reset preview failed"
        );
        let co2 = image(&dest, "ResetCo2")?;
        let tvoc = image(&dest, "ResetTvoc")?;
        let checked = if i == 2 { "checked" } else { "" };
        nav.push_str(&format!(
            r#"<label><input type="radio" name="step" id="s{i}" {checked}>{title}</label>"#
        ));
        html.push_str(&format!("main:has(#s{i}:checked) #p{i}{{display:grid}}"));
        let elapsed = (at as f64 / 1000.).to_string().replace('.', ",");
        screens.push_str(&format!(r#"<section id="p{i}"><p><b>{elapsed} с</b> · {note}</p><img alt="CO₂" src="{co2}"><img alt="TVOC" src="{tvoc}"></section>"#));
    }
    html.push_str(&format!("</style><main><h1>Сброс датчиков</h1><p>Qingping CGS1 · Снимки egui на виртуальной шкале времени</p><nav>{nav}</nav>{screens}</main></html>"));
    let out = root().join("panel/private/sensor-reset.html");
    fs::write(&out, html)?;
    println!("{}", out.display());
    Ok(())
}

#[test]
fn page_catalogue() {
    assert_eq!(
        (PAGES.len(), SYSTEM.len(), SAVERS.len(), CASES.len()),
        (9, 10, 5, 9)
    );
}
