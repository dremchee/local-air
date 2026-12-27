#![deny(unsafe_code)]

// Only the host previews and simulator examples can run without the CGS1 driver ABI.
#[cfg(all(target_os = "linux", target_arch = "arm", not(target_env = "gnu")))]
compile_error!(
    "CGS1 air-display requires glibc for Mali-400. Build with panel/scripts/arm-cargo.sh."
);

use air_display::{
    nav::Page,
    touch::{self, Pointer},
    Pixel, Preview, Result, KEYS, SIDE,
};
use std::{fs, io, path::Path, time::Instant};
mod device;
#[cfg(target_os = "linux")]
use device::panel;
mod preview;

// Leave host previews and ARM development binaries intact. With a constant
// switch the firmware linker can drop the entire development dispatch.
const DEV_TOOLS: bool = !cfg!(all(
    feature = "compact-firmware",
    target_arch = "arm",
    target_os = "linux"
));

fn save(dir: &Path, name: &str, pixels: &[Pixel]) -> Result<()> {
    let dest = io::BufWriter::new(fs::File::create_new(dir.join(format!("{name}.png")))?);
    let mut enc = png::Encoder::new(dest, SIDE as u32, SIDE as u32);
    enc.set_color(png::ColorType::Rgb);
    let mut writer = enc.write_header()?;
    let rgb: Vec<u8> = pixels.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
    writer.write_image_data(&rgb)?;
    writer.finish()?;
    Ok(())
}

fn gesture(ui: &mut Preview, x: i32, y: i32, end_x: i32, end_y: i32) -> Result<()> {
    let mut touch = touch::Touch::default();
    let mut changed = false;
    for (kind, code, value) in [
        (3, 47, 0),
        (3, 57, 1),
        (3, 53, x),
        (3, 54, y),
        (0, 0, 0),
        (3, 53, end_x),
        (3, 54, end_y),
        (0, 0, 0),
        (3, 57, -1),
        (0, 0, 0),
    ] {
        if let Some(event) = touch.event(kind, code, value) {
            changed |= ui.app.input(event);
        }
    }
    if !changed {
        return Err("gesture ignored".into());
    }
    Ok(())
}

fn preview_history(
    mut ui: Preview,
    dir: &Path,
    day: &serde_json::Value,
    month: &serde_json::Value,
) -> Result<()> {
    use air_display::history::Window;
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut charts: Vec<_> = KEYS.iter().copied().enumerate().collect();
    if day.get("indices").is_some() || month.get("indices").is_some() {
        charts.extend([(2, "poa"), (4, "pmv")]);
    }
    let count = charts.len();
    for (i, key) in charts {
        ui.app.navigation.selected = i;
        ui.render(&mut pixels)?;
        let y = if key != KEYS[i] {
            293
        } else {
            save(dir, key, &pixels)?;
            ui.app.history_button_y() as i32 + 40
        };
        gesture(&mut ui, 650, y, 650, y)?;
        let mut positions = Vec::new();
        for (win, data) in [(Window::Day, day), (Window::Month, month)] {
            if win == Window::Month {
                gesture(&mut ui, 510, 659, 510, 659)?;
            }
            if ui.app.history_request() != Some(win) || ui.app.history_metric().key() != Some(key) {
                return Err(format!("wrong chart requested for {key}").into());
            }
            ui.app.set_history(data)?;
            ui.render(&mut pixels)?;
            save(dir, &format!("{key}-{}", win.name()), &pixels)?;
            gesture(&mut ui, 50, 415, 550, 415)?;
            gesture(&mut ui, 550, 415, 50, 415)?;
            gesture(&mut ui, 635, 370, 635, 370)?;
            positions.push((
                win,
                ui.app.history.cursor,
                ui.app.navigation.scroll,
                ui.app.history_request(),
            ));
        }
        gesture(&mut ui, 665, 60, 665, 60)?;
        if ui.app.navigation.page != Page::Legend || ui.app.history_metric().key() != Some(key) {
            return Err(format!("wrong legend for {key}").into());
        }
        ui.render(&mut pixels)?;
        save(dir, &format!("{key}-legend"), &pixels)?;
        let cursor = ui.app.history.cursor;
        if key == "pm25" {
            // The standard selector follows the full, localized description.
            loop {
                let previous = ui.app.navigation.scroll;
                gesture(&mut ui, 350, 670, 350, 135)?;
                if ui.app.navigation.scroll == previous {
                    break;
                }
            }
            ui.render(&mut pixels)?;
            save(dir, "pm25-standard", &pixels)?;
            // Operate on this preview's in-memory preferences only.
            let initial = ui.app.screen.prefs.units.china;
            for china in [!initial, initial] {
                gesture(&mut ui, 180, 668, 180, 668)?;
                if ui.app.navigation.page != Page::Units(air_display::units::View::HistoryStandard)
                {
                    return Err("PM standard unavailable from legend".into());
                }
                let y = if china { 160 } else { 260 };
                gesture(&mut ui, 300, y, 300, y)?;
                gesture(&mut ui, 55, 60, 55, 60)?;
                if ui.app.navigation.page != Page::Legend
                    || ui.app.screen.prefs.units.china != china
                {
                    return Err("PM standard did not return to legend".into());
                }
                if china != initial {
                    ui.render(&mut pixels)?;
                    save(dir, "pm25-alt-standard", &pixels)?;
                }
            }
        }
        gesture(&mut ui, 55, 60, 55, 60)?;
        if ui.app.navigation.page != Page::History
            || ui.app.history.window != Window::Month
            || ui.app.history.cursor != cursor
            || ui.app.history_metric().key() != Some(key)
        {
            return Err(format!("chart selection lost for {key}").into());
        }
        for (win, cursor, scroll, request) in positions {
            let x = if win == Window::Day { 180 } else { 525 };
            gesture(&mut ui, x, 660, x, 660)?;
            if (
                ui.app.history.window,
                ui.app.history.cursor,
                ui.app.navigation.scroll,
                ui.app.history_request(),
            ) != (win, cursor, scroll, request)
            {
                return Err(format!("lost {key} {win:?} on tab roundtrip").into());
            }
        }
        gesture(&mut ui, 55, 60, 55, 60)?;
        if ui.app.navigation.page != Page::Sensors || ui.app.navigation.selected != i {
            return Err("chart return failed".into());
        }
        ui.app.clear_history();
    }
    println!("PASS display preview {count} charts, 2 windows, legends and navigation");
    Ok(())
}

fn preview(mut ui: Preview, dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut times = Vec::new();
    for n in 0..5 {
        if n > 0 {
            gesture(&mut ui, 135, 471, 135, 471)?;
        }
        let i = (2 + n) % 5;
        if ui.app.navigation.selected != i {
            return Err("sensor tap failed".into());
        }
        let now = Instant::now();
        ui.render(&mut pixels)?;
        times.push(now.elapsed().as_micros());
        save(dir, KEYS[i], &pixels)?;
    }
    for (x, y, xx, yy, page, name) in [
        (600, 340, 120, 340, Page::Quick, "settings"),
        (555, 360, 555, 360, Page::Menu, "menu"),
        (300, 684, 300, 150, Page::Menu, "menu-bottom"),
        (60, 60, 60, 60, Page::Quick, ""),
        (120, 340, 600, 340, Page::Sensors, ""),
    ] {
        gesture(&mut ui, x, y, xx, yy)?;
        if ui.app.navigation.page != page {
            return Err("wrong page".into());
        }
        ui.render(&mut pixels)?;
        if !name.is_empty() {
            save(dir, name, &pixels)?;
        }
    }
    println!("PASS egui cards, quick settings, scroll and back, render_us={times:?}");
    Ok(())
}

fn profile(mut ui: Preview, warm: bool) -> Result<()> {
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let start = Instant::now();
    ui.render(&mut pixels)?;
    let first = start.elapsed().as_micros();
    let before = Instant::now();
    if warm {
        ui.egui.prepare_cards(&mut ui.app, &mut pixels)?;
    }
    let setup = before.elapsed().as_micros();
    let mut times = Vec::new();
    for i in 1..=10 {
        std::thread::sleep(std::time::Duration::from_millis(200));
        ui.app.input(Pointer::button(132., 620., true));
        let start = Instant::now();
        if !ui.app.input(Pointer::button(132., 620., false))
            || ui.app.navigation.selected != (2 + 2 * i) % 5
        {
            return Err("wrong selection".into());
        }
        ui.render(&mut pixels)?;
        std::hint::black_box(&pixels);
        times.push(start.elapsed().as_micros());
    }
    println!("warm={warm} first_us={first} prepare_us={setup} release_us={times:?}");
    Ok(())
}

fn preview_settings(mut ui: Preview, dir: &Path) -> Result<()> {
    use air_display::screen::Mode;
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut shot = |ui: &mut Preview, name: &str| -> Result<()> {
        ui.render(&mut pixels)?;
        save(dir, name, &pixels)
    };
    let tap = |ui: &mut Preview, x, y| gesture(ui, x, y, x, y);
    ui.app.battery = Some(80);
    ui.app.screen.level = 510;
    ui.app.screen.prefs.manual = 510;
    ui.app.screen.seconds = 18 * 3600 + 41 * 60 + 25;
    gesture(&mut ui, 650, 350, 120, 350)?;
    tap(&mut ui, 360, 356)?;
    shot(&mut ui, "LightAdjust-auto")?;
    tap(&mut ui, 530, 380)?;
    shot(&mut ui, "LightAdjust")?;
    tap(&mut ui, 350, 640)?;
    tap(&mut ui, 550, 356)?;
    preview::open_tile(&mut ui, Page::Screen)?;
    shot(&mut ui, "ScreenPage")?;
    tap(&mut ui, 590, 160)?;
    shot(&mut ui, "ScreenPage-auto")?;
    tap(&mut ui, 120, 455)?;
    shot(&mut ui, "ScreenAutoOffPage")?;
    tap(&mut ui, 250, 255)?;
    shot(&mut ui, "Adapter")?;
    tap(&mut ui, 500, 155)?;
    shot(&mut ui, "Battery")?;
    tap(&mut ui, 55, 55)?;
    tap(&mut ui, 200, 155)?;
    shot(&mut ui, "Night")?;
    tap(&mut ui, 250, 255)?;
    shot(&mut ui, "From")?;
    for _ in 0..3 {
        tap(&mut ui, 60, 60)?;
    }
    tap(&mut ui, 130, 360)?;
    shot(&mut ui, "ScreenSaverPage")?;
    tap(&mut ui, 240, 150)?;
    shot(&mut ui, "SaverTimer")?;
    tap(&mut ui, 60, 60)?;
    for (j, kind) in air_display::screen::SAVERS.into_iter().enumerate() {
        tap(&mut ui, 240, 260)?;
        tap(
            &mut ui,
            240,
            air_display::settings::row(j).center().y as i32,
        )?;
        tap(&mut ui, 60, 60)?;
        tap(&mut ui, 250, 660)?;
        if ui.app.screen.mode != Mode::Saver || ui.app.screen.prefs.saver_kind() != kind {
            return Err("preview failed".into());
        }
        shot(&mut ui, &format!("Saver-{kind}"))?;
        tap(&mut ui, 60, 60)?;
        if ui.app.navigation.page != Page::Saver || ui.app.screen.mode != Mode::Active {
            return Err("wake leaked a tap".into());
        }
    }
    println!("PASS settings preview and wake");
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--device-layout"] {
        println!("{}", device_paths::LAYOUT);
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    if args == ["--recover-settings"] {
        device::station_panel::check_recovery()?;
        air_display::services::backup::recover_backup()?;
        return air_display::wifi_driver::recover_settings();
    }
    if let Some((flag, ids)) = args.split_first() {
        if flag == "--station-panel" {
            #[cfg(target_os = "linux")]
            {
                air_journal::init(Path::new(device_paths::ROOT), "panel");
                return panel::run_station(ids);
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = ids;
                return Err(format!("{flag} requires CGS1 Linux").into());
            }
        }
    }
    #[cfg(target_os = "linux")]
    if args == ["--scanout"] {
        return panel::scanout();
    }
    if !DEV_TOOLS {
        return Err("unsupported display command".into());
    }
    if let [flag, folder] = args.as_slice() {
        if flag == "--boot-preview" {
            let mut pixels = vec![[0; 4]; SIDE * SIDE];
            air_display::ui::render_boot(&mut pixels)?;
            fs::create_dir_all(folder)?;
            return save(Path::new(folder), "boot", &pixels);
        }
    }
    #[cfg(target_os = "linux")]
    if args == ["--inspect"] {
        return panel::inspect();
    }
    #[cfg(target_os = "linux")]
    if let [flag, ids @ ..] = args.as_slice() {
        if flag == "--panel" || flag == "--dev-panel" {
            return panel::run(ids, flag == "--dev-panel");
        }
    }
    let load = |file: &String| -> Result<Preview> {
        let mut ui = Preview::new()?;
        let mut state: serde_json::Value = serde_json::from_reader(fs::File::open(file)?)?;
        // Offline captures can include the raw API even on a newer station.
        // The archive file's own offsets_applied flag selects the treatment.
        if let Some(fields) = state.as_object_mut() {
            fields.remove("history_display");
        }
        ui.app.observe(&state)?;
        Ok(ui)
    };
    match args.as_slice(){
        #[cfg(not(target_arch = "arm"))]
        [flag,bundle,folder] if flag=="--bundle-preview"=>preview::bundle::run(Path::new(bundle),Path::new(folder))?,
        [flag,file,folder] if flag=="--mqtt-preview"=>preview::mqtt(&serde_json::from_reader(fs::File::open(file)?)?,Path::new(folder))?,
        [flag,city,endpoint,folder] if flag=="--outdoor-preview"=>preview::forecast::outdoor(city,Path::new(endpoint),Path::new(folder))?,
        [flag,source,folder] if flag=="--forecast-preview"=>preview::forecast::run(Path::new(source),Path::new(folder))?,
        [flag,file,folder] if flag=="--guide-preview"=>preview::guide(load(file)?,Path::new(folder))?,
        [flag,file,folder] if flag=="--locale-preview"=>preview::languages(load(file)?,Path::new(folder))?,
        [flag,file,folder] if flag=="--services-preview"=>preview::services(load(file)?,Path::new(folder))?,
        [flag,file,folder] if flag=="--system-preview"=>preview::system(load(file)?,Path::new(folder))?,
        [flag,file,folder] if flag=="--reset-preview"=>preview::sensor_reset(load(file)?,Path::new(folder))?,
        [flag,file,folder] if flag=="--motion-preview"=>preview::motion(load(file)?,Some(Path::new(folder)))?,
        [flag,file] if flag=="--motion-profile"=>preview::motion(load(file)?,None)?,
        [flag,file,folder] if flag=="--screen-preview"=>preview_settings(load(file)?,Path::new(folder))?,
        #[cfg(target_os="linux")]
        [flag,folder] if flag=="--check-display"=>panel::check_display(Path::new(folder))?,
        [flag,file,day,month,folder] if flag=="--history-preview"=>preview_history(load(file)?,Path::new(folder),&serde_json::from_reader(fs::File::open(day)?)?,&serde_json::from_reader(fs::File::open(month)?)?)?,
        [flag,file,mode] if flag=="--profile" && matches!(mode.as_str(),"cold"|"warm")=>profile(load(file)?,mode=="warm")?,
        [file,folder,battery,link] if matches!(link.as_str(),"online"|"offline")=>{
            let mut ui=load(file)?;
            let percent = battery.parse::<u8>()?;
            if percent>100{return Err("invalid battery".into())}
            ui.app.battery=Some(percent);
            use air_display::wifi_driver::Link;
            ui.app.set_link(if link=="online" { Link::Online(Some(4)) } else { Link::Offline }, std::time::Duration::ZERO);
            preview(ui,Path::new(folder))?;
        }
        _=>return Err("usage: air-display STATE.json OUTPUT_DIR BATTERY_PERCENT online|offline or --guide-preview STATE.json OUTPUT_DIR or --profile STATE.json cold|warm or --services-preview STATE.json OUTPUT_DIR or --mqtt-preview HEALTH.json OUTPUT_DIR or --reset-preview STATE.json OUTPUT_DIR".into())
    }
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines().filter(|l| l.starts_with("VmHWM:")) {
            println!("{line}")
        }
    }
    Ok(())
}
