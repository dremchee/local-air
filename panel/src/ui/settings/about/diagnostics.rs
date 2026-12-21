//! Sensor and touch diagnostics, with a separate confirmation for OEM recovery.
use super::About;
use crate::locale::{Key, Locale};
use crate::ui::widgets::fit_label;
use crate::ui::*;
use crate::{update::State, web::Phase};
use air_ui::widget::list::{Item, Line, List};
use egui::Stroke;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diagnostic {
    Overview,
    Sensor(usize),
    Screen,
    Restore,
    /// Turns the debug log on or off without leaving the overview.
    Journal,
    /// Deletes the debug log without leaving the overview.
    ClearJournal,
}

/// What the overview shows of the debug log. Only a program on the device
/// has a journal directory; previews show the switch unavailable.
#[derive(Default)]
pub(crate) struct Journal {
    on: bool,
    size: u64,
    checked: Option<std::time::Instant>,
}

impl Journal {
    pub(crate) fn refresh(&mut self) {
        if let Some(dir) = air_journal::dir() {
            self.on = air_journal::enabled(dir);
            self.size = air_journal::size(dir);
        }
        self.checked = Some(std::time::Instant::now());
    }

    /// The size grows while the log is on.
    fn poll(&mut self, now: std::time::Instant) {
        if self
            .checked
            .is_none_or(|t| now.duration_since(t) >= std::time::Duration::from_secs(2))
        {
            self.refresh();
        }
    }

    fn toggle(&mut self) -> bool {
        let Some(dir) = air_journal::dir() else {
            return false;
        };
        let _ = air_journal::set_enabled(dir, !self.on);
        self.refresh();
        true
    }

    fn clear(&mut self) -> bool {
        let Some(dir) = air_journal::dir() else {
            return false;
        };
        let _ = air_journal::clear(dir);
        self.refresh();
        true
    }
}

// Same sensor indices as the main page. The overview keeps the two climate
// readings together even when another sensor is selected on the home screen.
const ORDER: [usize; 5] = [2, 0, 1, 4, 3];

#[derive(Default)]
pub(super) struct Sample {
    raw: Option<f64>,
    age_ms: Option<u64>,
    polls: Option<u64>,
    failures: Option<u64>,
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

    pub(crate) fn observe(&mut self, snapshot: &Value) {
        self.samples = KEYS.map(|key| {
            let item = &snapshot["sensors"][key];
            Sample {
                raw: item["raw"]
                    .as_f64()
                    .filter(|v| v.is_finite() && v.abs() < 99999.),
                age_ms: item["age_ms"].as_u64(),
                polls: item["polls"].as_u64(),
                failures: item["failures"].as_u64(),
            }
        });
    }
}

impl Navigation {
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
        !matches!(self.update.state(), State::Unavailable | State::Checking)
            && !self.update.trial()
            && self.firmware.can_restore()
    }

    pub fn poll_firmware(&mut self, dir: &std::path::Path, now: std::time::Instant) -> bool {
        let on_page = matches!(
            self.page,
            Page::Update | Page::Diagnostics(Diagnostic::Overview | Diagnostic::Restore)
        );
        let active = self.screen.mode == crate::screen::Mode::Active
            && self.power == crate::system::Power::Closed;
        if on_page && active {
            self.about.journal.poll(now);
        }
        let changed = self.firmware.poll(dir, now, on_page && active);
        if self.page == Page::Diagnostics(Diagnostic::Restore)
            && !matches!(
                self.firmware.phase,
                Phase::ConfirmStock
                    | Phase::Returning
                    | Phase::StockFailed
                    | Phase::Power
                    | Phase::Failed
            )
        {
            self.step_back(Page::Diagnostics(Diagnostic::Overview));
            return true;
        }
        changed
    }

    pub(crate) fn diagnostic_input(&mut self, view: Diagnostic, start: Pos2, end: Pos2) -> bool {
        if view == Diagnostic::Restore {
            if self.firmware.phase != Phase::ConfirmStock {
                return false;
            }
            if settings::footer_tapped(start, end) {
                self.firmware.cancel();
                self.step_back(Page::Diagnostics(Diagnostic::Overview));
                return true;
            }
            return settings::hit(4, start, end)
                && self.firmware.approve(std::time::Instant::now());
        }
        if view != Diagnostic::Overview {
            return false;
        }
        let list = self.overview_list(self.scroll.round(), |_| String::new());
        let Some(&next) = list.tap(start, end) else {
            return false;
        };
        match next {
            Diagnostic::Journal => return self.about.journal.toggle(),
            Diagnostic::ClearJournal => {
                return self.about.journal.size > 0 && self.about.journal.clear()
            }
            _ => (),
        }
        if next == Diagnostic::Restore
            && !(self.stock_action_enabled()
                && self.firmware.confirm_stock(std::time::Instant::now()))
        {
            return false;
        }
        self.page = Page::Diagnostics(next);
        true
    }
}

fn status(m: &Measurement, locale: Locale) -> &'static str {
    let key = if m.state == "preparing" && m.remaining_ms.is_some() {
        Key::WarmingUp
    } else {
        m.message()
    };
    locale.text(key)
}

fn number(n: Option<f64>, unit: &str) -> String {
    let Some(n) = n else { return "—".into() };
    let value = format!("{n:.3}");
    format!(
        "{} {unit}",
        value.trim_end_matches('0').trim_end_matches('.')
    )
}

impl Egui {
    fn diagnostic_details(&self, i: usize, locale: Locale) -> Option<[(Key, String); 6]> {
        let t = |k| locale.text(k);
        let sample = self.nav.about.samples.get(i)?;
        // Both values refer to the same snapshot in the driver's native
        // units, before applying the panel's preferences for the cards.
        let unit = units::Units::default().localized_label(crate::SENSORS[i], locale);
        let value = self.originals[i];
        let raw = value.and(sample.raw);
        let count = |n: Option<u64>| n.map_or_else(|| "—".into(), |x| x.to_string());
        let age = sample.age_ms.map_or_else(
            || "—".into(),
            |age| format!("{age} {}", t(Key::DiagnosticMs)),
        );
        Some([
            (
                Key::DiagnosticStatus,
                status(&self.values[i], locale).to_owned(),
            ),
            (Key::DiagnosticRaw, number(raw, unit)),
            (Key::DiagnosticValue, number(value, unit)),
            (Key::DiagnosticAge, age),
            (Key::DiagnosticPolls, count(sample.polls)),
            (Key::DiagnosticErrors, count(sample.failures)),
        ])
    }

    pub(super) fn diagnostic_page(&self, p: &Painter, view: Diagnostic) {
        if view == Diagnostic::Restore {
            return self.firmware_view(p, true);
        }
        let prefs = self.nav.screen.prefs;
        let locale = prefs.locale;
        let t = |k| locale.text(k);
        let title = match view {
            Diagnostic::Screen => t(Key::DiagnosticScreen),
            Diagnostic::Sensor(i) if i < KEYS.len() => t(crate::sensor::name(crate::SENSORS[i])),
            _ => t(Key::Diagnostics),
        };
        let header = if view == Diagnostic::Overview {
            &self.fixed_header()
        } else {
            p
        };
        self.page_header(header, title);
        if view == Diagnostic::Sensor(2) {
            subscript(p, pos2(130., 60.));
        }
        match view {
            Diagnostic::Overview => {
                let scroll = self.nav.visual_scroll();
                let p = &self.scrolling_body(p, settings::LIST);
                let value = |i: usize| {
                    let m = &self.values[i];
                    if m.value.is_some() {
                        format!(
                            "{} {}",
                            m.display,
                            prefs.units.localized_label(SENSORS[i], locale)
                        )
                    } else {
                        status(m, locale).into()
                    }
                };
                let switch = |y, on| self.nav.motion.switch(y, on);
                let mut list = self.nav.overview_list(scroll, value);
                // The stock page laid out every row, the hidden ones too.
                list.paint_hidden = true;
                list.paint_with(p, self.marks(), switch, |row, rect| {
                    // CO2 has its subscript drawn over the name.
                    if ORDER.get(row) == Some(&2) {
                        subscript(p, pos2(60., rect.top() + 40.));
                    }
                });
                self.fade_under_header(p, nav::MENU_TOP, scroll);
                self.scroll_indicator(p, settings::row(5).bottom());
            }
            Diagnostic::Sensor(i) => {
                let Some(rows) = self.diagnostic_details(i, locale) else {
                    return;
                };
                for (index, (key, text)) in rows.into_iter().enumerate() {
                    p.rect_filled(settings::row(index), settings::RADIUS, settings::SURFACE);
                    self.plain_row(p, index, t(key), &text);
                }
            }
            Diagnostic::Restore | Diagnostic::Journal | Diagnostic::ClearJournal => {
                unreachable!()
            }
            Diagnostic::Screen => test_pattern(p, self.nav.about.crosshair, locale),
        }
    }
}

// Roboto on this device lacks a subscript two.
fn subscript(p: &Painter, origin: Pos2) {
    let width = p
        .layout_no_wrap(
            "CO".into(),
            FontId::proportional(air_ui::text::LABEL),
            Color32::WHITE,
        )
        .size()
        .x;
    p.text(
        origin + vec2(width + 1., 5.),
        Align2::LEFT_CENTER,
        "2",
        FontId::proportional(22.),
        Color32::WHITE,
    );
}

fn test_pattern(p: &Painter, contact: Option<Pos2>, locale: Locale) {
    // All coordinates are in the same 720 px space as the live input driver.
    let colors = [
        Color32::WHITE,
        Color32::YELLOW,
        Color32::from_rgb(0, 255, 255),
        Color32::GREEN,
        Color32::from_rgb(255, 0, 255),
        Color32::RED,
        Color32::BLUE,
        Color32::BLACK,
    ];
    for (i, c) in colors.into_iter().enumerate() {
        p.rect_filled(
            Rect::from_min_size(pos2(90. * i as f32, 120.), vec2(90., 100.)),
            0.,
            c,
        );
    }
    for i in 0..=8 {
        let d = 90. * i as f32;
        let grid = Stroke::new(2_f32, settings::SURFACE);
        p.line_segment([pos2(d, 270.), pos2(d, 720.)], grid);
        if d >= 270. {
            p.line_segment([pos2(0., d), pos2(720., d)], grid);
        }
    }
    let text = if let Some(pos) = contact {
        let accent = color::INFO_BRIGHT;
        // Keep the colour reference and the readout clear, including when
        // the contact itself lies on top of them.
        let stroke = Stroke::new(2_f32, accent);
        p.line_segment([pos2(pos.x, 270.), pos2(pos.x, 720.)], stroke);
        if pos.y >= 270. {
            p.line_segment([pos2(0., pos.y), pos2(720., pos.y)], stroke);
            p.circle_filled(pos, 12., accent);
            p.circle_filled(pos, 5., Color32::WHITE);
        }
        format!("X  {:.0}      Y  {:.0}", pos.x, pos.y)
    } else {
        locale.text(Key::DiagnosticTouch).to_owned()
    };
    fit_label(
        p,
        360.,
        245.,
        Align2::CENTER_CENTER,
        &text,
        Color32::WHITE,
        650.,
    );
}

#[cfg(test)]
mod tests;
