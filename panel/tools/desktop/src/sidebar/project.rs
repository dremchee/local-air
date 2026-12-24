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
    /// Take an add-on of the monitor off it, by its place in the list.
    Remove(usize),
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
    if view.group(ui, title(y), "Project", NAME) {
        y += HEAD;
        match info.path {
            Some(path) => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                text(ui, LEFT, y + 28., &name.to_string_lossy(), TEXT);
                text(ui, LEFT, y + 52., &shorten(ui, path), LABEL);
                let status = match &app.addons.open().error {
                    _ if info.building => "Building…",
                    Some(error) => error,
                    None if app.addons.open().manifest.is_some() => "Running",
                    None => "Starting…",
                };
                y = wrapped(ui, LEFT, y + 76., status, LABEL) + 20.;
            }
            None => {
                let at = row(ui, &mut y, true);
                text(ui, LEFT, at, "No project is open", LABEL);
            }
        }
        let at = row(ui, &mut y, false);
        if link(ui, LEFT, at, "Open…", NAME) {
            view.action = Some(Action::Open);
        }
        if info.folder {
            if link(ui, 104., at, "Rebuild", NAME) {
                view.action = Some(Action::Rebuild);
            }
            if link(ui, 190., at, "Show in Finder", NAME) {
                view.action = Some(Action::Reveal);
            }
            let at = row(ui, &mut y, false);
            let color = if info.packing { LABEL } else { NAME };
            if link(ui, LEFT, at, "Package", color) && !info.packing {
                view.action = Some(Action::Package);
            }
            let upload = "Package and upload";
            if link(ui, 104., at, upload, color) && !info.packing {
                view.action = Some(Action::Upload);
            }
            if let Some(status) = info.status {
                y = wrapped(ui, LEFT, y + 20., status, LABEL) + 16.;
            }
        }
    } else {
        y += HEAD;
    }
    let Some(manifest) = app.addons.open().manifest.clone() else {
        fill(ui, y - top);
        return false;
    };
    divider(ui, y, DIVIDER);
    if view.group(ui, title(y), "Open on the display", NAME) {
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
        y += HEAD + 8.;
        for (i, (place, name)) in places.into_iter().enumerate() {
            let x = if i % 2 == 0 { LEFT } else { 190. };
            let line = y + LINK * (i / 2) as f32 + LINK / 2. + BASE;
            if link(ui, x, line, name, NAME) {
                show(app, place);
                changed = true;
            }
        }
        y += LINK * rows as f32 + 8.;
    } else {
        y += HEAD;
    }
    if !manifest.settings.is_empty() {
        divider(ui, y, DIVIDER);
        if view.group(ui, title(y), "Add-on settings", NAME) {
            y += HEAD;
            for (i, setting) in manifest.settings.iter().enumerate() {
                let at = row(ui, &mut y, i == 0);
                let value = app.addons.open().value(setting);
                match &setting.kind {
                    Kind::Toggle(_) => {
                        if checkbox(ui, at, &setting.title, value != 0) {
                            app.addons.open_mut().change(i);
                            changed = true;
                        }
                    }
                    Kind::Choice { options, .. } => {
                        let names: Vec<_> = options.iter().map(String::as_str).collect();
                        let current = names[value as usize];
                        text(ui, LEFT, at, &setting.title, LABEL);
                        let next = menu(ui, &setting.key, at, current, &names);
                        // Settings only step, so step up to the choice.
                        let steps = next.map_or(0, |next| {
                            let count = names.len();
                            (next + count - value as usize) % count
                        });
                        for _ in 0..steps {
                            app.addons.open_mut().change(i);
                        }
                        changed |= steps > 0;
                    }
                }
            }
        } else {
            y += HEAD;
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
            app.navigation.page = Page::AddonHome(0);
        }
        Place::Home => air_journal::report!("add-on: set the clock first"),
        Place::Screen(i) => app.navigation.page = Page::Addon(i),
        Place::Saver => {
            app.screen.prefs.select_addon_saver(0);
            app.screen.show_saver();
        }
        Place::Menu => app.navigation.page = Page::AddonMenu,
    }
}
