//! Runs the code of an add-on with API 2 behind its screens: gives it the
//! readings, settings and taps of the simulator and shows what it draws.
use crate::log::{self, Entry};
use air_display::{
    app::packages::{CarouselScreen, Registry},
    history::Window,
    locale::Locale,
    nav::Page,
    Preview, SENSORS,
};
use air_lua::{Action, Addon, Inputs, Reading, Status};
use air_package::{Package, Problem, Value};
use std::path::Path;

pub struct Program {
    addon: Addon,
    /// The screen on the display, which gets `show`, `hide` and events.
    shown: Option<usize>,
    /// The last error, reported once until the add-on runs again.
    error: Option<Problem>,
}

fn inputs(ui: &Preview, values: &[Value]) -> Inputs {
    let app = &ui.app;
    let reading = |card: usize| {
        let (value, state) = app.package_reading(card);
        let status = match (value, state) {
            (Some(_), _) => Status::Ok,
            (None, "collecting" | "preparing" | "initializing") => Status::Warming,
            (None, "stale") => Status::Stale,
            (None, _) => Status::Missing,
        };
        Reading { status, value }
    };
    Inputs {
        sensors: SENSORS
            .iter()
            .enumerate()
            .map(|(card, &sensor)| (sensor, reading(card)))
            .collect(),
        settings: values.to_vec(),
        russian: app.screen.prefs.locale == Locale::Ru,
        clock: ui.egui.clock_texts(app),
    }
}

/// The add-on screen on the display. The simulator has one add-on.
fn shown(ui: &Preview) -> Option<usize> {
    ui.app.package_screen_at().map(|at| at.screen)
}

fn at(screen: usize) -> CarouselScreen {
    CarouselScreen { package: 0, screen }
}

impl Program {
    /// Load the add-on in `dir`, draw its screens and only then put it in
    /// place of the current one.
    pub fn load(
        dir: &Path,
        store: &Path,
        ui: &mut Preview,
        log: &mut Vec<Entry>,
    ) -> Result<Self, Vec<Problem>> {
        let mut addon = Addon::load(dir)?;
        let mut registry = Registry::default();
        registry.add(addon.package.clone());
        // The stored settings decide what the first view shows.
        registry.store_in(store);
        let installed = &mut registry.installed[0];
        let drawn = Self::draw_all(&mut addon, ui, &installed.values, &mut installed.package);
        messages(&mut addon, log);
        drawn?;
        let before = shown(ui).map(|screen| {
            let old = &ui.app.packages.installed[0].package.screens[screen];
            (old.id.clone(), ui.app.navigation.page)
        });
        ui.egui.replace_packages(&mut ui.app, registry);
        // Stay on the screen the author works on.
        if let Some((id, page)) = before {
            let screens = &ui.app.packages.installed[0].package.screens;
            let same = screens.iter().position(|screen| screen.id == id);
            ui.app.navigation.page = match (same, page) {
                (Some(screen), Page::PackageScreen(..)) => Page::PackageScreen(0, screen as u8),
                (Some(screen), _) => {
                    let carousel = ui.app.packages.carousel();
                    let place = carousel.iter().position(|&shown| shown == at(screen));
                    place.map_or(Page::Sensors, |place| Page::Carousel(place as u8))
                }
                (None, Page::PackageScreen(..)) => Page::Addons,
                (None, _) => Page::Sensors,
            };
        }
        Ok(Self {
            addon,
            shown: None,
            error: None,
        })
    }

    fn draw_all(
        addon: &mut Addon,
        ui: &mut Preview,
        values: &[Value],
        package: &mut Package,
    ) -> Result<(), Vec<Problem>> {
        let inputs = inputs(ui, values);
        addon
            .update(inputs, false)
            .map_err(|problem| vec![problem])?;
        let check = ui.egui.package_check();
        for screen in 0..package.screens.len() {
            package.screens[screen].body = addon.view(screen)?;
            // The screens after this one are still empty.
            let problems = check(package);
            if !problems.is_empty() {
                let place = |problem| addon.locate(screen, problem);
                return Err(problems.into_iter().map(place).collect());
            }
        }
        Ok(())
    }

    /// Pass what happened since the last call to the add-on and show its new
    /// screens. True when the display may have changed.
    pub fn tick(&mut self, ui: &mut Preview, log: &mut Vec<Entry>) -> bool {
        let taps = std::mem::take(&mut ui.app.packages.taps);
        let Some(installed) = ui.app.packages.installed.first() else {
            return false;
        };
        let inputs = inputs(ui, &installed.values);
        let mut results = Vec::new();
        let now = shown(ui);
        if now != self.shown {
            if let Some(screen) = self.shown {
                results.push(self.addon.hide(screen));
            }
            results.push(self.addon.update(inputs, false));
            if let Some(screen) = now {
                results.push(self.addon.show(screen));
            }
            self.shown = now;
        } else {
            results.push(self.addon.update(inputs, now.is_some()));
        }
        for tap in taps {
            if let Some((id, point)) = ui.egui.package_target(tap) {
                results.push(self.addon.tap(tap.at.screen, &id, point));
            }
        }
        let mut changed = false;
        let mut problems = Vec::new();
        for result in results {
            match result {
                Ok(actions) => {
                    for action in actions {
                        act(ui, action);
                        changed = true;
                    }
                }
                Err(problem) => problems.push(problem),
            }
        }
        // A neighbour shows during a swipe, so all screens stay current.
        let drawn = self.addon.dirty();
        if drawn {
            changed = true;
            for screen in 0..self.addon.package.screens.len() {
                let body = self.addon.view(screen).and_then(|body| {
                    ui.egui
                        .set_package_screen(&mut ui.app, at(screen), body)
                        .map_err(|found| {
                            found
                                .into_iter()
                                .map(|p| self.addon.locate(screen, p))
                                .collect()
                        })
                });
                problems.extend(body.err().unwrap_or_default());
            }
        }
        changed |= messages(&mut self.addon, log);
        if let Some(problem) = problems.into_iter().next() {
            if self.error.as_ref() != Some(&problem) {
                eprintln!("The add-on failed: {problem}");
                log::problem(log, "Error", &problem);
                self.error = Some(problem);
                changed = true;
            }
        } else if drawn && self.error.take().is_some() {
            log::push(log, "Running again".into(), String::new(), false);
        }
        changed
    }
}

/// Copy the messages of `air.log`. True when there were some.
fn messages(addon: &mut Addon, log: &mut Vec<Entry>) -> bool {
    let messages = addon.take_log();
    let any = !messages.is_empty();
    for message in messages {
        eprintln!("{}: {}", message.place, message.text);
        log::push(log, message.place, message.text, false);
    }
    any
}

fn act(ui: &mut Preview, action: Action) {
    match action {
        Action::Open(screen) => ui.app.open_package_screen(at(screen)),
        Action::Back => ui.app.leave_package_screen(),
        Action::OpenHistory { sensor, period } => {
            let window = match period {
                air_package::api2::Period::Day => Window::Day,
                air_package::api2::Period::Month => Window::Month,
            };
            ui.app
                .open_package_history(air_display::card(sensor), window);
        }
    }
}

#[cfg(test)]
mod tests;
