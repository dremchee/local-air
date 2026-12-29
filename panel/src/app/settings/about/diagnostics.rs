//! Sensor and touch diagnostics, with a separate confirmation for OEM recovery.
use super::About;
use crate::{
    app::App, input::geometry::Point, locale::Key, nav::Page, services::online::lcd::Phase,
    settings, update::State,
};
use air_ui::widget::list::{Item, Line, List};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diagnostic {
    Overview,
    System,
    Processes,
    Sensor(usize),
    Screen,
    Restore,
    /// Turns the debug log on or off without leaving the overview.
    Journal,
    /// Deletes the debug log without leaving the overview.
    ClearJournal,
}

// Same sensor indices as the main page. The overview keeps the two climate
// readings together even when another sensor is selected on the home screen.
pub(crate) const ORDER: [usize; 5] = [2, 0, 1, 4, 3];

#[derive(Default)]
pub(crate) struct Sample {
    pub(crate) raw: Option<f64>,
    pub(crate) age_ms: Option<u64>,
    pub(crate) polls: Option<u64>,
    pub(crate) failures: Option<u64>,
}

impl About {
    pub(crate) fn web_samples(&self) -> Vec<Value> {
        self.samples
            .iter()
            .map(|s| {
                serde_json::json!({
                    "raw":s.raw, "age":s.age_ms, "polls":s.polls, "failures":s.failures
                })
            })
            .collect()
    }

    pub(crate) fn observe(&mut self, snapshot: &air_sensors::state::StationState) {
        self.samples = crate::SENSORS.map(|sensor| {
            let item = snapshot.sensors.get(sensor);
            Sample {
                raw: item.raw.filter(|v| v.is_finite() && v.abs() < 99999.),
                age_ms: item.age_ms,
                polls: item.polls,
                failures: item.failures,
            }
        });
    }
}

pub(crate) const TABLE_TOP: f32 = 276.;
pub(crate) const ROW: f32 = 86.;

pub(crate) fn table_top(scroll: f32) -> f32 {
    (TABLE_TOP - scroll).max(settings::TOP)
}

impl App {
    pub(crate) fn processes_limit(&self) -> f32 {
        (TABLE_TOP + ROW * (1 + self.about.resources.processes.len()) as f32
            - (settings::top(5) + settings::HEIGHT))
            .max(0.)
    }

    pub fn poll_resources(&mut self, now: std::time::Instant) -> bool {
        let processes = self.navigation.page == Page::Diagnostics(Diagnostic::Processes);
        let visible = matches!(
            self.navigation.page,
            Page::Diagnostics(Diagnostic::Overview | Diagnostic::System | Diagnostic::Processes)
        ) && self.screen.mode == crate::screen::Mode::Active
            && self.power == crate::system::Power::Closed;
        // Both views share one sampler. A background browser must not redraw the LCD.
        let web = self
            .about
            .web_resources_until
            .is_some_and(|until| now < until);
        let tasks = self
            .about
            .web_processes_until
            .is_some_and(|until| now < until);
        let changed =
            self.about
                .resources
                .poll(now, visible || web, (visible && processes) || tasks)
                && visible;
        if processes && changed {
            self.navigation.scroll = self.navigation.scroll.min(self.processes_limit());
        }
        changed
    }

    /// The diagnostics overview: each sensor with `value` of it, the screen
    /// test and the return to the stock firmware. It scrolls by `offset`.
    pub(crate) fn overview_list(
        &self,
        offset: f32,
        value: impl Fn(usize) -> String,
    ) -> List<'static, Diagnostic> {
        let locale = self.screen.prefs.locale;
        let link = |name, value, action| Item::new(Line::Link { name, value }, action);
        let mut items: Vec<_> = ORDER
            .into_iter()
            .map(|i| {
                link(
                    locale.text(crate::sensor::name(crate::SENSORS[i])),
                    value(i),
                    Diagnostic::Sensor(i),
                )
            })
            .collect();
        items.push(link(
            locale.text(Key::DiagnosticScreen),
            String::new(),
            Diagnostic::Screen,
        ));
        items.push(link(
            locale.text(Key::System),
            format!("{} {}", locale.text(Key::Cpu), self.about.resources.cpu()),
            Diagnostic::System,
        ));
        items.push(Item::new(
            Line::Switch {
                name: locale.text(Key::DebugJournal),
                on: self.about.journal.on,
                available: air_journal::dir().is_some(),
            },
            Diagnostic::Journal,
        ));
        items.push(Item::new(
            Line::Button {
                text: locale.text(Key::ClearJournal),
                kind: air_ui::widget::Button::Secondary,
                enabled: self.about.journal.size > 0,
            },
            Diagnostic::ClearJournal,
        ));
        items.push(Item::new(
            Line::Button {
                text: locale.text(Key::StockRestore),
                kind: air_ui::widget::Button::Secondary,
                enabled: self.stock_action_enabled(),
            },
            Diagnostic::Restore,
        ));
        List::new(settings::LIST_ROWS, items).scrolled(settings::LIST, offset)
    }

    fn stock_action_enabled(&self) -> bool {
        !matches!(
            self.maintenance.update.state(),
            State::Unavailable | State::Checking
        ) && !self.maintenance.update.trial()
            && self.maintenance.firmware.can_restore()
    }

    pub fn poll_firmware(&mut self, dir: &std::path::Path, now: std::time::Instant) -> bool {
        let on_page = matches!(
            self.navigation.page,
            Page::Update | Page::Diagnostics(Diagnostic::Overview | Diagnostic::Restore)
        );
        let active = self.screen.mode == crate::screen::Mode::Active
            && self.power == crate::system::Power::Closed;
        if on_page && active {
            self.about.journal.poll(now);
        }
        let changed = self.maintenance.firmware.poll(dir, now, on_page && active);
        if self.navigation.page == Page::Diagnostics(Diagnostic::Restore)
            && !matches!(
                self.maintenance.firmware.phase,
                Phase::ConfirmStock
                    | Phase::Returning
                    | Phase::StockFailed
                    | Phase::Power
                    | Phase::Failed
            )
        {
            self.navigation
                .step_back(Page::Diagnostics(Diagnostic::Overview));
            return true;
        }
        changed
    }

    pub(crate) fn diagnostic_input(&mut self, view: Diagnostic, start: Point, end: Point) -> bool {
        if view == Diagnostic::Restore {
            if self.maintenance.firmware.phase != Phase::ConfirmStock {
                return false;
            }
            if settings::footer_tapped(start, end) {
                self.maintenance.firmware.cancel();
                self.navigation
                    .step_back(Page::Diagnostics(Diagnostic::Overview));
                return true;
            }
            return settings::hit(4, start, end)
                && self.maintenance.firmware.approve(std::time::Instant::now());
        }
        if view == Diagnostic::System && settings::footer_tapped(start, end) {
            self.navigation.page = Page::Diagnostics(Diagnostic::Processes);
            self.navigation.scroll = 0.;
            return true;
        }
        if view == Diagnostic::Processes {
            use crate::services::resources::Sort;
            let y = table_top(self.navigation.scroll.round());
            let column = |p: Point| {
                if !(y..y + ROW).contains(&p.y) {
                    return None;
                }
                match p.x {
                    338. ..518. => Some(Sort::Cpu),
                    518. ..=690. => Some(Sort::Memory),
                    _ => None,
                }
            };
            let Some(sort) = column(start).filter(|s| Some(*s) == column(end)) else {
                return false;
            };
            self.about.resources.sort_by(sort);
            self.navigation.scroll = 0.;
            return true;
        }
        if view != Diagnostic::Overview {
            return false;
        }
        let list = self.overview_list(self.navigation.scroll.round(), |_| String::new());
        let Some(&next) = list.tap(start, end) else {
            return false;
        };
        match next {
            Diagnostic::System => {
                self.about.diagnostics_scroll = self.navigation.scroll;
                self.navigation.scroll = 0.;
            }
            Diagnostic::Journal => {
                let was_on = self.about.journal.on;
                let handled = self.about.journal.toggle();
                if was_on != self.about.journal.on {
                    if let Some(i) = list.items.iter().position(|item| item.action == Some(next)) {
                        self.navigation
                            .motion
                            .switched(list.row(i).center().y, self.about.journal.on);
                    }
                }
                return handled;
            }
            Diagnostic::ClearJournal => {
                return self.about.journal.size > 0 && self.about.journal.clear()
            }
            _ => (),
        }
        if next == Diagnostic::Restore
            && !(self.stock_action_enabled()
                && self
                    .maintenance
                    .firmware
                    .confirm_stock(std::time::Instant::now()))
        {
            return false;
        }
        self.navigation.page = Page::Diagnostics(next);
        true
    }
}

#[cfg(test)]
mod tests;
