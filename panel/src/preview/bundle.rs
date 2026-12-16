//! Exercise the real read-only check on a copy, including the on-screen button.
use super::*;
use air_display::{
    locale::Locale,
    update::{Checker, State},
};

pub fn run(root: &Path, dir: &Path) -> Result<()> {
    let mut ui = Egui::new()?;
    ui.nav.update = Checker::preview(root);
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.nav.page = Page::Update;
    gesture(&mut ui, 360, 660, 360, 660)?;
    if ui.nav.update.state() != State::Checking {
        return Err("file check did not start".into());
    }
    while !ui.nav.update.poll() {
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut count = 0;
    for locale in Locale::ALL {
        if locale.chinese() && !ui.nav.cjk {
            continue;
        }
        ui.nav.screen.prefs.locale = locale;
        for (page, name) in [(Page::About, "About"), (Page::Update, "Update")] {
            ui.nav.page = page;
            ui.render(&mut pixels)?;
            save(dir, &format!("{locale:?}-{name}"), &pixels)?;
            count += 1;
        }
    }
    if ui.nav.update.state() != State::Passed {
        return Err("bundle check failed".into());
    }
    let (station, panel) = ui.nav.update.ids().ok_or("missing build IDs")?;
    println!("PASS {count} frames, local-air {station}, air-display {panel}");
    Ok(())
}
