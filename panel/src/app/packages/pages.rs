//! The rows of the package pages and their taps. A page is built from the
//! checked description of its package. See `EXTENSIONS.md`.
use super::{CarouselScreen, ScreenTap, MAX_CAROUSEL};
use crate::{
    app::App,
    input::geometry::{point, Point},
    locale::Key,
    nav::Page,
    settings,
    wifi::KeyboardKey,
};
use air_package::{Kind, Package, Value as Setting};
use air_ui::widget::{
    list::{Item, Line, List},
    quick,
};

/// A row of a package page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PackageRow {
    Screen(usize),
    Setting(usize),
}

/// The page of a package: a row for each of its screens, then its
/// settings, a switch for each toggle and a row with the current value for
/// every other setting, scrolled by `scroll`. `values` holds one value per
/// setting.
pub(crate) fn settings_list<'a>(
    package: &'a Package,
    values: &[Setting],
    russian: bool,
    scroll: f32,
) -> List<'a, PackageRow> {
    let screens = package.screens.iter().enumerate().map(|(index, screen)| {
        let line = Line::Link {
            name: screen.title.get(russian),
            value: String::new(),
        };
        Item::new(line, PackageRow::Screen(index))
    });
    let settings =
        package
            .settings
            .items
            .iter()
            .zip(values)
            .enumerate()
            .map(|(index, (setting, value))| {
                let name = setting.label.get(russian);
                let line = match (&setting.kind, value) {
                    (Kind::Toggle { .. }, &Setting::Toggle(on)) => Line::Switch {
                        name,
                        on,
                        available: true,
                    },
                    _ => Line::Link {
                        name,
                        value: setting.show(value, russian),
                    },
                };
                Item::new(line, PackageRow::Setting(index))
            });
    let items = screens.chain(settings).collect();
    List::new(settings::LIST_ROWS, items).scrolled(settings::LIST, scroll)
}

/// A row of the Add-ons page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AddonRow {
    HomeScreens,
    Package(u8),
}

/// How far a list of `rows` settings rows scrolls.
fn max_scroll(rows: usize) -> f32 {
    (rows as f32 * settings::PITCH - settings::LIST.height()).max(0.)
}

impl App {
    /// Package text has English and Russian. Other languages show English.
    pub(crate) fn russian(&self) -> bool {
        self.screen.prefs.locale == crate::locale::Locale::Ru
    }

    /// The home screens row while a package has screens, the installed
    /// packages, each opening its settings, then the ones that failed to
    /// load.
    pub(crate) fn addons_list(&self, scroll: f32) -> List<'_, AddonRow> {
        let russian = self.russian();
        let registry = &self.packages;
        let locale = self.screen.prefs.locale;
        let screens = (registry.screens().next().is_some()).then(|| {
            let line = Line::Link {
                name: locale.text(Key::HomeScreens),
                value: registry.carousel_len().to_string(),
            };
            Item::new(line, AddonRow::HomeScreens)
        });
        let installed = registry
            .installed
            .iter()
            .enumerate()
            .map(|(index, installed)| {
                let manifest = &installed.package.manifest;
                let line = Line::Link {
                    name: manifest.name.get(russian),
                    value: manifest.version.to_string(),
                };
                Item::new(line, AddonRow::Package(index as u8))
            });
        let failed = registry.failed.iter().map(|failed| {
            Item::still(Line::Info {
                name: &failed.name,
                value: self.screen.prefs.locale.text(Key::AddonFailed).into(),
                dimmed: true,
            })
        });
        let rows = screens.into_iter().chain(installed).chain(failed).collect();
        List::new(settings::LIST_ROWS, rows).scrolled(settings::LIST, scroll)
    }

    pub(crate) fn addons_max_scroll(&self) -> f32 {
        let screens = usize::from(self.packages.screens().next().is_some());
        max_scroll(screens + self.packages.installed.len() + self.packages.failed.len())
    }

    /// Every package screen with a switch for the home row. A full row
    /// leaves the switches of the other screens unavailable.
    pub(crate) fn home_screens_list(&self, scroll: f32) -> List<'_, CarouselScreen> {
        let russian = self.russian();
        let registry = &self.packages;
        let full = registry.carousel().len() >= MAX_CAROUSEL;
        let items = registry
            .screens()
            .map(|at| {
                let on = registry.shown(at);
                let screen = &registry.installed[at.package].package.screens[at.screen];
                let line = Line::Switch {
                    name: screen.title.get(russian),
                    on,
                    available: on || !full,
                };
                Item::new(line, at)
            })
            .collect();
        List::new(settings::LIST_ROWS, items).scrolled(settings::LIST, scroll)
    }

    pub(crate) fn home_screens_max_scroll(&self) -> f32 {
        max_scroll(self.packages.screens().count())
    }

    /// The options of a choice setting, the current one marked. A tap
    /// gives the option's index.
    pub(crate) fn choice_list(
        &self,
        package: u8,
        setting: u8,
        scroll: f32,
    ) -> Option<List<'static, usize>> {
        let installed = self.packages.installed.get(usize::from(package))?;
        let setting = usize::from(setting);
        let Kind::Choice { options, .. } = &installed.package.settings.items.get(setting)?.kind
        else {
            return None;
        };
        let current = installed.values.get(setting)?;
        let russian = self.russian();
        let items = options
            .iter()
            .enumerate()
            .map(|(index, (_, label))| {
                let line = Line::Choice {
                    name: label.get(russian).to_owned(),
                    detail: "",
                    chosen: *current == Setting::Choice(index),
                };
                Item::new(line, index)
            })
            .collect();
        Some(List::new(settings::LIST_ROWS, items).scrolled(settings::LIST, scroll))
    }

    pub(crate) fn choice_max_scroll(&self, package: u8, setting: u8) -> f32 {
        let options = self
            .packages
            .installed
            .get(usize::from(package))
            .and_then(|installed| installed.package.settings.items.get(usize::from(setting)));
        match options.map(|s| &s.kind) {
            Some(Kind::Choice { options, .. }) => max_scroll(options.len()),
            _ => 0.,
        }
    }

    pub(crate) fn package_max_scroll(&self, index: u8) -> f32 {
        let installed = self.packages.installed.get(usize::from(index));
        max_scroll(installed.map_or(0, |installed| {
            installed.package.screens.len() + installed.values.len()
        }))
    }

    /// A tap on a package page. `None`: not a package page.
    pub(crate) fn package_tap(&mut self, start: Point, end: Point) -> Option<bool> {
        match self.navigation.page {
            Page::Addons => {
                // Inside the section: back returns to the list at its top,
                // and from there to the menu where it was.
                self.navigation.page =
                    match self.addons_list(self.navigation.scroll).tap(start, end) {
                        Some(&AddonRow::Package(index)) => Page::PackageSettings(index),
                        Some(&AddonRow::HomeScreens) => Page::HomeScreens,
                        None => return Some(false),
                    };
                self.navigation.scroll = 0.;
                Some(true)
            }
            Page::HomeScreens => {
                let list = self.home_screens_list(self.navigation.scroll);
                let Some(&at) = list.tap(start, end) else {
                    return Some(false);
                };
                let index = self.packages.screens().position(|s| s == at)?;
                let y = list.row(index).center().y;
                let on = !self.packages.shown(at);
                if !self.packages.show_screen(at, on) {
                    return Some(false);
                }
                self.navigation.motion.switched(y, on);
                Some(true)
            }
            Page::PackageSettings(index) => {
                let index = usize::from(index);
                let installed = self.packages.installed.get(index)?;
                let list = settings_list(
                    &installed.package,
                    &installed.values,
                    self.russian(),
                    self.navigation.scroll,
                );
                let screens = installed.package.screens.len();
                let setting = match list.tap(start, end) {
                    Some(&PackageRow::Setting(setting)) => setting,
                    Some(&PackageRow::Screen(screen)) => {
                        self.open_package_screen(CarouselScreen {
                            package: index,
                            screen,
                        });
                        return Some(true);
                    }
                    None => return Some(false),
                };
                let y = list.row(screens + setting).center().y;
                let kind = &installed.package.settings.items[setting].kind;
                let editor = match kind {
                    Kind::Choice { .. } => Some(Page::PackageChoice(index as u8, setting as u8)),
                    Kind::Number { .. } => Some(Page::PackageNumber(index as u8, setting as u8)),
                    Kind::Text { max, .. } => {
                        let max = *max;
                        let text = match &installed.values[setting] {
                            Setting::Text(text) => text.clone(),
                            _ => String::new(),
                        };
                        let keyboard = &mut self.editors.package_keyboard;
                        *keyboard = Default::default();
                        keyboard.preset(&text, text_limit(max));
                        keyboard.configure(self.screen.prefs.locale, self.editors.english_input);
                        Some(Page::PackageText(index as u8, setting as u8))
                    }
                    Kind::Time { .. } => {
                        if let Setting::Time(minutes) = installed.values[setting] {
                            self.editors.datetime.begin_night(minutes);
                        }
                        Some(Page::PackageTime(index as u8, setting as u8))
                    }
                    _ => None,
                };
                if let Some(page) = editor {
                    self.navigation.page = page;
                    self.navigation.scroll = 0.;
                    return Some(true);
                }
                if !self.packages.toggle(index, setting) {
                    return Some(false);
                }
                let on = self.packages.installed[index].values[setting] == Setting::Toggle(true);
                self.navigation.motion.switched(y, on);
                Some(true)
            }
            Page::PackageChoice(package, setting) => {
                let list = self.choice_list(package, setting, self.navigation.scroll)?;
                let Some(&option) = list.tap(start, end) else {
                    return Some(false);
                };
                self.packages
                    .choose(usize::from(package), usize::from(setting), option);
                self.navigation.step_back(Page::PackageSettings(package));
                self.navigation.scroll = 0.;
                Some(true)
            }
            Page::Quick => {
                let centers = self.quick_centers()?;
                let index = quick::button_at(centers.len(), start, end);
                match index {
                    Some(0) => self.open_wifi(),
                    Some(1) => self.navigation.page = Page::Light,
                    Some(2) => {
                        self.navigation.page = Page::Menu;
                        self.navigation.scroll = 0.;
                    }
                    Some(index) => {
                        let button = self.packages.quick_buttons()[index - 3];
                        if let Some(screen) = self.packages.quick_screen(button) {
                            self.go_to(Page::PackageScreen(button.package as u8, screen as u8));
                            return Some(true);
                        }
                        return Some(self.packages.press_quick(button));
                    }
                    None => return Some(false),
                }
                Some(true)
            }
            Page::PackageText(package, setting) => {
                let schema = self.text_setting(package, setting)?.clone();
                let Kind::Text { max, .. } = schema.kind else {
                    return None;
                };
                let keyboard = &mut self.editors.package_keyboard;
                if keyboard.place_cursor(start, end) {
                    return Some(true);
                }
                let key = keyboard.hit(start, end)?;
                if key == KeyboardKey::Submit {
                    let text = keyboard.text().to_owned();
                    if !self
                        .packages
                        .set_text(usize::from(package), usize::from(setting), &text)
                    {
                        return Some(false);
                    }
                    self.editors.package_keyboard = Default::default();
                    self.navigation.step_back(Page::PackageSettings(package));
                    self.navigation.scroll = 0.;
                    return Some(true);
                }
                // The schema counts characters, the keyboard counts bytes.
                let full = keyboard.text().chars().count() >= max;
                if full && matches!(key, KeyboardKey::Char(_) | KeyboardKey::Space) {
                    return Some(false);
                }
                self.navigation.motion.key_tapped(end);
                keyboard.press(key, text_limit(max));
                if key == KeyboardKey::Language {
                    self.editors.english_input = keyboard.language == crate::keyboard::Layout::En;
                }
                Some(true)
            }
            Page::PackageNumber(package, setting) => {
                let steps = STEPPERS
                    .iter()
                    .find(|(_, center)| {
                        [start, end]
                            .iter()
                            .all(|at| (*at - *center).length() <= STEPPER_RADIUS + 14.)
                    })
                    .map(|(steps, _)| *steps)?;
                Some(
                    self.packages
                        .step(usize::from(package), usize::from(setting), steps),
                )
            }
            Page::PackageScreen(..) | Page::Carousel(_) => {
                let at = self.package_screen_at()?;
                // Nobody takes them while no add-on program runs.
                if self.packages.taps.len() < 8 {
                    self.packages.taps.push(ScreenTap { at, start, end });
                }
                Some(false)
            }
            _ => None,
        }
    }

    /// The package screen on the display.
    pub fn package_screen_at(&self) -> Option<CarouselScreen> {
        match self.navigation.page {
            Page::PackageScreen(package, screen) => Some(CarouselScreen {
                package: package.into(),
                screen: screen.into(),
            }),
            Page::Carousel(place) => self.packages.carousel().get(usize::from(place)).copied(),
            _ => None,
        }
    }

    /// Open a package screen, as a tile of the quick panel does.
    pub fn open_package_screen(&mut self, at: CarouselScreen) {
        self.go_to(Page::PackageScreen(at.package as u8, at.screen as u8));
        self.navigation.scroll = 0.;
    }

    /// Go back from an open package screen. A home screen has no way back.
    pub fn leave_package_screen(&mut self) {
        if let Page::PackageScreen(package, _) = self.navigation.page {
            self.navigation.go_back(Page::PackageSettings(package));
        }
    }

    /// A reading in card order as an add-on may use it: the value with the
    /// offsets in the unit of the collector, and the state without one.
    pub fn package_reading(&self, card: usize) -> (Option<f64>, &str) {
        (self.adjusted_value(card), &self.station.values[card].state)
    }

    /// Open the chart of a reading in card order.
    pub fn open_package_history(&mut self, card: usize, window: crate::history::Window) {
        self.navigation.selected = card;
        self.open_history(window);
    }

    /// Centers of the quick panel buttons while packages add some. `None`
    /// keeps the stock layout of three buttons.
    pub fn quick_centers(&self) -> Option<Vec<Point>> {
        let extra = self.packages.quick_buttons().len();
        (extra > 0).then(|| quick::centers(3 + extra))
    }

    /// Where the brightness icon sits while the slider is closed.
    pub(crate) fn light_icon(&self) -> Point {
        match self.quick_centers() {
            Some(centers) => point(centers[1].x - 40., centers[1].y - 40.),
            None => crate::nav::QUICK_LIGHT.icon,
        }
    }

    /// The label of the setting on a time page.
    pub(crate) fn package_time_title(&self) -> Option<&str> {
        let Page::PackageTime(package, setting) = self.navigation.page else {
            return None;
        };
        let installed = self.packages.installed.get(usize::from(package))?;
        let setting = installed.package.settings.items.get(usize::from(setting))?;
        Some(setting.label.get(self.russian()))
    }

    /// The schema of the setting on a text page.
    pub(crate) fn text_setting(&self, package: u8, setting: u8) -> Option<&air_package::Setting> {
        let installed = self.packages.installed.get(usize::from(package))?;
        let schema = installed.package.settings.items.get(usize::from(setting))?;
        matches!(schema.kind, Kind::Text { .. }).then_some(schema)
    }

    /// The setting and value of a number page.
    pub(crate) fn number_setting(
        &self,
        package: u8,
        setting: u8,
    ) -> Option<(&air_package::Setting, &Setting)> {
        let installed = self.packages.installed.get(usize::from(package))?;
        let setting = usize::from(setting);
        let schema = installed.package.settings.items.get(setting)?;
        matches!(schema.kind, Kind::Number { .. })
            .then_some((schema, installed.values.get(setting)?))
    }
}

/// Bytes for `max` characters of any script.
fn text_limit(max: usize) -> usize {
    max * 4
}

/// The minus and plus buttons of a number page, by their step.
pub(crate) const STEPPERS: [(i32, Point); 2] = [(-1, point(150., 330.)), (1, point(570., 330.))];
pub(crate) const STEPPER_RADIUS: f32 = 56.;
