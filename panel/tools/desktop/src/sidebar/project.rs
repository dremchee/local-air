//! The tab of the add-on: its folder, the places it draws and its settings.
use super::{screens::wake, View};
use crate::{
    kit::{
        button, cross, dropdown, folder, icon_button, tail, text, text_fit, text_right,
        theme::{BASE, DIM, ERROR_TEXT, GAP, LABEL, LEFT, RIGHT, SUCCESS, TEXT, WARNING},
        width, Column, Style,
    },
    monitor::Monitor,
};
use air_addon::wire::{Kind, Manifest};
use air_display::{app::App, nav::Page};
use egui::{pos2, Ui};
use std::path::Path;

/// What the tab asks of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Choose another folder.
    Open,
    /// Stop the local project and forget its folder.
    Close,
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
    pub waiting: bool,
}

/// A place of the add-on on the display.
#[derive(Clone, Copy)]
enum Place {
    Home,
    Screen(u8),
    Saver,
    Menu,
}

/// `path` as a person writes it.
fn written(path: &Path) -> String {
    let home = std::env::var_os("HOME");
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The open project in one line: a folder that opens in the Finder, the name,
/// where it is and how it does. A message of the add-on stands below.
fn opened(column: &mut Column, view: &mut View, info: Info, app: &App, path: &Path) {
    let addon = app.addons.open();
    let (state, ink) = match &addon.error {
        _ if info.building => ("Building…", WARNING),
        _ if info.failed => ("Failed", ERROR_TEXT),
        Some(_) => ("Stopped", ERROR_TEXT),
        None if addon.manifest.is_some() => ("Running", SUCCESS),
        None => ("Starting…", WARNING),
    };
    let at = column.row();
    let ui = &*column.ui;
    if icon_button(ui, "folder", pos2(LEFT + 8., at - BASE), folder)
        .on_hover_text("Show in Finder")
        .clicked()
    {
        view.action = Some(Action::Reveal);
    }
    let close = pos2(RIGHT - 8., at - BASE);
    if info.packing {
        cross(ui, close, DIM);
    } else if icon_button(ui, "close project", close, cross)
        .on_hover_text("Close project")
        .clicked()
    {
        view.action = Some(Action::Close);
    }
    let status_right = RIGHT - 32.;
    text_right(ui, status_right, at, state, ink);
    let from = LEFT + 28.;
    let end = status_right - width(ui, state) - 12.;
    let name = path.file_name().unwrap_or(path.as_os_str());
    let after = text_fit(ui, from, at, &name.to_string_lossy(), TEXT, end - from) + 10.;
    // The folder around it, while there is room to tell something.
    if let Some(parent) = path.parent().filter(|_| end - after > 48.) {
        text(
            ui,
            after,
            at,
            &tail(ui, &written(parent), end - after),
            LABEL,
        );
    }
    if let Some(error) = &addon.error {
        if !info.building && !info.failed {
            column.note(error);
        }
    }
}

/// The buttons under the project.
fn buttons(column: &mut Column, view: &mut View, info: Info) {
    let count = if info.folder { 2 } else { 1 };
    let places = column.cells(count, count, GAP);
    let open = match info.path {
        Some(_) => Style::Secondary,
        None => Style::Primary,
    };
    if button(column.ui, places[0], "Open…", open) {
        view.action = Some(Action::Open);
    }
    let Some(place) = places.get(1) else {
        return;
    };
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
    if let Some(i) = dropdown(column.ui, *place, "Package", &items) {
        view.action = Some([Action::Package, action, Action::Rebuild][i]);
    }
}

/// True when the display changed.
pub(super) fn draw(ui: &mut Ui, view: &mut View, info: Info, app: &mut App) -> bool {
    let mut column = Column::new(ui);
    let mut changed = false;
    if column.group(&mut view.folded, "Project") {
        match info.path {
            Some(path) => opened(&mut column, view, info, app, path),
            None => {
                column.named("No project is open");
            }
        }
        buttons(&mut column, view, info);
    }
    if let Some(manifest) = app.addons.open().manifest.clone() {
        if column.group(&mut view.folded, "Open on the display") {
            changed |= places(&mut column, app, &manifest);
        }
        if !manifest.settings.is_empty() && column.group(&mut view.folded, "Add-on settings") {
            changed |= settings(&mut column, app, &manifest);
        }
    }
    column.finish();
    changed
}

/// A button for each place the add-on draws.
fn places(column: &mut Column, app: &mut App, manifest: &Manifest) -> bool {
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
    let mut changed = false;
    let cells = column.cells(places.len(), 2, 1.5 * GAP);
    for ((place, name), cell) in places.into_iter().zip(cells) {
        if button(column.ui, cell, name, Style::Secondary) {
            show(app, place);
            changed = true;
        }
    }
    changed
}

fn settings(column: &mut Column, app: &mut App, manifest: &Manifest) -> bool {
    let mut changed = false;
    for (i, setting) in manifest.settings.iter().enumerate() {
        let value = app.addons.open().value(setting);
        // Settings only step, so step up to the choice.
        let steps = match &setting.kind {
            Kind::Toggle(_) => usize::from(column.checkbox(&setting.title, value != 0)),
            Kind::Choice { options, .. } => {
                let names: Vec<_> = options.iter().map(String::as_str).collect();
                let value = value as usize;
                let next = column.choice(&setting.title, names[value], &names);
                next.map_or(0, |next| (next + names.len() - value) % names.len())
            }
        };
        for _ in 0..steps {
            app.addons.open_mut().change(i);
        }
        changed |= steps > 0;
    }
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
