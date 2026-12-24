//! The tab of the add-on: its folder, the places it draws and its settings.
use super::*;
use crate::monitor::Monitor;
use air_addon::wire::Kind;
use air_ui::color;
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

/// What the panel knows about the opened project and the monitor on USB.
#[derive(Clone, Copy, Default, Hash)]
pub struct Info<'a> {
    pub path: Option<&'a Path>,
    /// It is a folder that can be built.
    pub folder: bool,
    pub building: bool,
    pub packing: bool,
    /// The last build failed.
    pub failed: bool,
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

/// The end of a long path, which tells more than its start, `room` wide.
fn shorten(ui: &Ui, path: &Path, room: f32) -> String {
    let home = std::env::var_os("HOME");
    let full = match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    };
    let mut shown = full.as_str();
    while !shown.is_empty() && width(ui, shown) > room - 16. {
        let mut chars = shown.chars();
        chars.next();
        shown = chars.as_str();
    }
    match shown.len() < full.len() {
        true => format!("…{shown}"),
        false => full,
    }
}

/// The open project in one line: a folder that opens in the Finder, the name,
/// where it is and how it does. A message of the add-on stands below. Returns
/// the end.
fn opened(ui: &Ui, view: &mut View, info: Info, app: &App, path: &Path, mut y: f32) -> f32 {
    let addon = app.addons.open();
    let (state, ink) = match &addon.error {
        _ if info.building => ("Building…", color::WARNING),
        _ if info.failed => ("Failed", color::ERROR_TEXT),
        Some(_) => ("Stopped", color::ERROR_TEXT),
        None if addon.manifest.is_some() => ("Running", color::SUCCESS),
        None => ("Starting…", color::WARNING),
    };
    let at = row(ui, &mut y, true);
    if folder(ui, pos2(LEFT + 8., at - BASE)) {
        view.action = Some(Action::Reveal);
    }
    text_right(ui, RIGHT, at, state, ink);
    let from = LEFT + 28.;
    let end = RIGHT - width(ui, state) - 12.;
    let name = path.file_name().unwrap_or(path.as_os_str());
    let name = elided(ui, &name.to_string_lossy(), TEXT, end - from);
    let after = from + name.size().x + 10.;
    let top = at - BASE - name.size().y / 2.;
    ui.painter().galley(pos2(from, top), name, TEXT);
    // The folder around it, while there is room to tell something.
    if let Some(parent) = path.parent().filter(|_| end - after > 48.) {
        text(ui, after, at, &shorten(ui, parent, end - after), LABEL);
    }
    match &addon.error {
        Some(error) if !info.building && !info.failed => {
            wrapped(ui, LEFT, y + 14., error, LABEL) + 16.
        }
        _ => y,
    }
}

pub(super) fn draw(ui: &mut Ui, view: &mut View, info: Info, app: &mut App) -> bool {
    let top = ui.max_rect().top();
    let mut y = top;
    let mut changed = false;
    if view.group(ui, title(y), "Project", NAME) {
        y += HEAD;
        match info.path {
            Some(path) => y = opened(ui, view, info, app, path, y),
            None => {
                let at = row(ui, &mut y, true);
                text(ui, LEFT, at, "No project is open", LABEL);
            }
        }
        separator(ui, y);
        let count = if info.folder { 2 } else { 1 };
        let line = y + GAP + BUTTON / 2.;
        let open = match info.path {
            Some(_) => Style::Secondary,
            None => Style::Primary,
        };
        if button(ui, cell(0, count, line), "Open…", open) {
            view.action = Some(Action::Open);
        }
        if info.folder {
            // An upload goes only to the monitor the window is connected to.
            let (upload, ready, action) = match info.monitor {
                None => ("Connect to upload", true, Action::Connect),
                Some(monitor) if monitor.answers() => ("Package and upload", true, Action::Upload),
                Some(monitor) => (monitor.silence(), false, Action::Upload),
            };
            let items = [
                ("Package to a file", !info.packing),
                (upload, ready && !info.packing),
                ("Rebuild", true),
            ];
            if let Some(i) = actions(ui, cell(1, 2, line), "Package", &items) {
                view.action = Some([Action::Package, action, Action::Rebuild][i]);
            }
        }
        y += BUTTON + 2. * GAP;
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
            let line = y + LINK * (i / 2) as f32 + LINK / 2.;
            if button(ui, cell(i % 2, 2, line), name, Style::Secondary) {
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
