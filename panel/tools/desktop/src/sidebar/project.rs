//! The tab of the add-on: its folder, the places it draws and its settings.
use super::*;
use crate::monitor::Monitor;
use air_addon::wire::Kind;
use std::path::Path;

/// What the tab asks of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Choose another folder.
    Open,
    /// Build the project again.
    Rebuild,
    /// Show the folder in the Finder.
    Reveal,
    /// Pack the add-on into the folder.
    Package,
    /// Pack it and put it on the monitor.
    Upload,
    /// Show the monitor on USB instead of the simulation.
    Connect,
    Disconnect,
    /// Take the add-on off the monitor.
    Remove,
}

/// What the tab knows about the opened project.
#[derive(Clone, Copy, Default, Hash)]
pub struct Info<'a> {
    pub path: Option<&'a Path>,
    /// It is a folder that can be built.
    pub folder: bool,
    pub building: bool,
    pub packing: bool,
    /// What became of the last package.
    pub status: Option<&'a str>,
    /// What the monitor on USB says, while the display shows it.
    pub monitor: Option<&'a Monitor>,
}

const ROW: f32 = 40.;

/// A place of the add-on on the display.
#[derive(Clone, Copy)]
enum Place {
    Home,
    Screen(u8),
    Saver,
    Menu,
}

/// The end of a long path, which tells more than its start.
fn shorten(ui: &Ui, path: &Path) -> String {
    let home = std::env::var_os("HOME");
    let full = match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    };
    let mut shown = full.as_str();
    while width(ui, shown) > RIGHT - LEFT - 16. {
        let mut chars = shown.chars();
        chars.next();
        shown = chars.as_str();
    }
    match shown.len() < full.len() {
        true => format!("…{shown}"),
        false => full,
    }
}

pub(super) fn draw(ui: &mut Ui, view: &mut View, info: Info, app: &mut App) -> bool {
    let top = ui.max_rect().top();
    let mut y = top;
    let mut changed = false;
    if view.group(ui, y + 39., "Project", NAME) {
        match info.path {
            Some(path) => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                text(ui, LEFT, y + 79., &name.to_string_lossy(), TEXT);
                text(ui, LEFT, y + 103., &shorten(ui, path), LABEL);
                let status = match &app.addon.error {
                    _ if info.building => "Building…",
                    Some(error) => error,
                    None if app.addon.manifest.is_some() => "Running",
                    None => "Starting…",
                };
                y = wrapped(ui, LEFT, y + 127., status, LABEL) + 33.;
            }
            None => {
                text(ui, LEFT, y + 79., "No project is open", LABEL);
                y += 112.;
            }
        }
        if link(ui, LEFT, y, "Open…", NAME) {
            view.action = Some(Action::Open);
        }
        if info.folder {
            if link(ui, 104., y, "Rebuild", NAME) {
                view.action = Some(Action::Rebuild);
            }
            if link(ui, 190., y, "Show in Finder", NAME) {
                view.action = Some(Action::Reveal);
            }
        }
        if info.folder {
            y += ROW;
            let color = if info.packing { LABEL } else { NAME };
            if link(ui, LEFT, y, "Package", color) && !info.packing {
                view.action = Some(Action::Package);
            }
            let upload = "Package and upload";
            if link(ui, 104., y, upload, color) && !info.packing {
                view.action = Some(Action::Upload);
            }
            if let Some(status) = info.status {
                y = wrapped(ui, LEFT, y + 30., status, LABEL);
            }
        }
        y += 24.;
    } else {
        y += FOLDED;
    }
    let Some(manifest) = app.addon.manifest.clone() else {
        fill(ui, y - top);
        return false;
    };
    divider(ui, y, DIVIDER);
    if view.group(ui, y + 39., "Open on the display", NAME) {
        let mut places = Vec::new();
        if manifest.home {
            places.push((Place::Home, "Home page"));
        }
        for (i, title) in (0..).zip(&manifest.screens) {
            places.push((Place::Screen(i), title.as_str()));
        }
        if manifest.saver {
            places.push((Place::Saver, "Screensaver"));
        }
        places.push((Place::Menu, "In Settings"));
        let rows = places.len().div_ceil(2);
        for (i, (place, title)) in places.into_iter().enumerate() {
            let x = if i % 2 == 0 { LEFT } else { 190. };
            let line = y + 79. + ROW * (i / 2) as f32;
            if link(ui, x, line, title, NAME) {
                show(app, place);
                changed = true;
            }
        }
        y += 63. + ROW * rows as f32;
    } else {
        y += FOLDED;
    }
    if !manifest.settings.is_empty() || manifest.saver {
        divider(ui, y, DIVIDER);
        if view.group(ui, y + 39., "Add-on settings", NAME) {
            y += 39.;
            for (i, setting) in manifest.settings.iter().enumerate() {
                if i > 0 {
                    divider(ui, y + 15., FAINT);
                }
                y += ROW;
                let value = app.addon.value(setting);
                let picked = match &setting.kind {
                    Kind::Toggle(_) => checkbox(ui, y, &setting.title, value != 0),
                    Kind::Choice { options, .. } => {
                        let names: Vec<_> = options.iter().map(String::as_str).collect();
                        let current = names[value as usize];
                        text(ui, LEFT, y, &setting.title, LABEL);
                        let next = menu(ui, &setting.key, y, current, &names);
                        // Settings only step, so step up to the choice.
                        let steps = next.map_or(0, |next| {
                            let count = names.len();
                            (next + count - value as usize) % count
                        });
                        for _ in 0..steps {
                            app.addon.change(i);
                        }
                        changed |= steps > 0;
                        false
                    }
                };
                if picked {
                    app.addon.change(i);
                    changed = true;
                }
            }
            if manifest.saver {
                if !manifest.settings.is_empty() {
                    divider(ui, y + 15., FAINT);
                }
                y += ROW;
                let on = app.addon.uses_saver();
                if checkbox(ui, y, "Use its screensaver", on) {
                    app.addon.toggle_saver();
                    changed = true;
                }
            }
            y += 24.;
        } else {
            y += FOLDED;
        }
    }
    fill(ui, y - top);
    changed
}

fn show(app: &mut App, place: Place) {
    wake(app);
    match place {
        // The home page stands left of the summary, which needs a clock.
        Place::Home if !app.screen.clock_unavailable => {
            app.navigation.page = Page::AddonHome;
        }
        Place::Home => air_journal::report!("add-on: set the clock first"),
        Place::Screen(i) => app.navigation.page = Page::Addon(i),
        Place::Saver => {
            if !app.addon.uses_saver() {
                app.addon.toggle_saver();
            }
            app.screen.show_saver();
        }
        Place::Menu => app.navigation.page = Page::AddonMenu,
    }
}
