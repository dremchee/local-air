//! The diagnostics pages and the confirmation of OEM recovery.
mod system;
use crate::about::Diagnostic;
use crate::locale::{Key, Locale};
use crate::ui::widgets::fit_label;
use crate::ui::*;
use egui::Stroke;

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
    fn diagnostic_details(
        &self,
        app: &App,
        i: usize,
        locale: Locale,
    ) -> Option<[(Key, String); 6]> {
        let t = |k| locale.text(k);
        let sample = app.about.samples.get(i)?;
        // Both values refer to the same snapshot in the driver's native
        // units, before applying the panel's preferences for the cards.
        let unit = units::Units::default().localized_label(crate::SENSORS[i], locale);
        let value = app.station.originals[i];
        let raw = value.and(sample.raw);
        let count = |n: Option<u64>| n.map_or_else(|| "—".into(), |x| x.to_string());
        let age = sample.age_ms.map_or_else(
            || "—".into(),
            |age| format!("{age} {}", t(Key::DiagnosticMs)),
        );
        Some([
            (
                Key::DiagnosticStatus,
                status(&app.station.values[i], locale).to_owned(),
            ),
            (Key::DiagnosticRaw, number(raw, unit)),
            (Key::DiagnosticValue, number(value, unit)),
            (Key::DiagnosticAge, age),
            (Key::DiagnosticPolls, count(sample.polls)),
            (Key::DiagnosticErrors, count(sample.failures)),
        ])
    }

    pub(super) fn diagnostic_page(&self, app: &App, p: &Painter, view: Diagnostic) {
        if view == Diagnostic::Restore {
            return self.firmware_view(app, p, true);
        }
        let prefs = app.screen.prefs;
        let locale = prefs.locale;
        let t = |k| locale.text(k);
        let title = match view {
            Diagnostic::System => t(Key::System),
            Diagnostic::Processes => t(Key::Processes),
            Diagnostic::Screen => t(Key::DiagnosticScreen),
            Diagnostic::Sensor(i) if i < KEYS.len() => t(crate::sensor::name(crate::SENSORS[i])),
            _ => t(Key::Diagnostics),
        };
        let header = if view == Diagnostic::Overview {
            &self.fixed_header()
        } else {
            p
        };
        self.page_header(app, header, title);
        if view == Diagnostic::Sensor(2) {
            subscript(p, pos2(130., 60.));
        }
        match view {
            Diagnostic::System => self.system_summary(app, p),
            Diagnostic::Processes => self.processes(app, p),
            Diagnostic::Overview => {
                let scroll = app.visual_scroll();
                let p = &self.scrolling_body(p, settings::LIST);
                let value = |i: usize| {
                    let m = &app.station.values[i];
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
                let switch = |y, on| app.navigation.motion.switch(y, on);
                let mut list = app.overview_list(scroll, value);
                // The stock page laid out every row, the hidden ones too.
                list.paint_hidden = true;
                list.paint_with(p, self.marks(), switch, |row, rect| {
                    // CO2 has its subscript drawn over the name.
                    if crate::about::diagnostics::ORDER.get(row) == Some(&2) {
                        subscript(p, pos2(60., rect.top() + 40.));
                    }
                });
                self.fade_under_header(p, nav::MENU_TOP, scroll);
                self.scroll_indicator(app, p, settings::row(5).bottom());
            }
            Diagnostic::Sensor(i) => {
                let Some(rows) = self.diagnostic_details(app, i, locale) else {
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
            Diagnostic::Screen => test_pattern(p, app.about.crosshair.map(Into::into), locale),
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
