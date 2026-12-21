//! Exercise the real read-only check on a copy before rendering the version screens.
use super::*;
use air_display::{
    locale::Locale,
    update::{Checker, State},
};

pub fn run(root: &Path, dir: &Path) -> Result<()> {
    let mut ui = Preview::new()?;
    ui.app.maintenance.update = Checker::preview(root);
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.app.navigation.page = Page::Update;
    ui.app.maintenance.update.start();
    if ui.app.maintenance.update.state() != State::Checking {
        return Err("file check did not start".into());
    }
    while !ui.app.maintenance.update.poll() {
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut count = 0;
    for locale in Locale::ALL {
        if locale.chinese() && !ui.app.editors.cjk {
            continue;
        }
        ui.app.screen.prefs.locale = locale;
        for (page, name) in [(Page::About, "About"), (Page::Update, "Update")] {
            ui.app.navigation.page = page;
            ui.render(&mut pixels)?;
            save(dir, &format!("{locale:?}-{name}"), &pixels)?;
            count += 1;
        }
    }
    if ui.app.maintenance.update.state() != State::Passed {
        return Err("bundle check failed".into());
    }
    let (station, panel) = ui.app.maintenance.update.ids().ok_or("missing build IDs")?;
    println!("PASS {count} frames, air-service {station}, air-display {panel}");
    Ok(())
}
