use crate::app::segments::Segments;
use crate::datetime::{
    columns, gmt, main_list, recovery::Phase, zones, Choice, Field, View, ZONES,
};
use crate::locale::Key;
use crate::ui::settings::{self, INSET, LIST, MUTED};
use crate::ui::widgets::{fit_font, fit_label, label, Button};
use crate::ui::*;

const WHITE: Color32 = Color32::WHITE;

impl Egui {
    pub(in crate::ui) fn datetime_page(&self, app: &App, p: &Painter) -> bool {
        let view = match app.navigation.page {
            Page::DateTime(view) => view,
            Page::NightTime(_) | Page::Pm25Time(_) | Page::PackageTime(..) => View::Time,
            _ => return false,
        };
        let clock = app.screen.prefs.clock;
        let locale = app.screen.prefs.locale;
        let editor = &app.editors.datetime;
        let unix = (!app.screen.clock_unavailable).then_some(app.screen.unix);
        let title = match view {
            View::Main => Key::DateTime,
            View::Review => Key::ReviewClock,
            View::Zone => Key::TimeZone,
            View::Date => Key::Date,
            View::Time
                if matches!(
                    app.navigation.page,
                    Page::NightTime(true) | Page::Pm25Time(true)
                ) =>
            {
                Key::NightFrom
            }
            View::Time
                if matches!(
                    app.navigation.page,
                    Page::NightTime(false) | Page::Pm25Time(false)
                ) =>
            {
                Key::NightUntil
            }
            View::Time => Key::Time,
        };
        let header = &self.fixed_header();
        air_ui::widget::Header {
            back: (!editor.recovery.busy()).then(|| self.icon("back")),
            ..air_ui::widget::Header::new(
                app.package_time_title().unwrap_or(locale.text(title)),
                self.icon("back"),
            )
            .width(480.)
        }
        .paint(header);
        match view {
            View::Main => {
                let restore = unix.is_none() && editor.recovery.min_ms.is_some();
                let list = main_list(&clock, locale, unix, restore);
                let motion = &app.navigation.motion;
                list.paint_moving(
                    p,
                    self.marks(),
                    |y, on| motion.switch(y, on),
                    motion.rows(),
                    motion.now,
                );
                // Without a clock the manual page has no room for a notice.
                if unix.is_none() && !restore && !clock.automatic {
                    return true;
                }
                let notice_row = list.items.len();
                if let Some(key) = app.clock_notice() {
                    let hint = locale.text(key);
                    let row = settings::row(notice_row);
                    let color = match key {
                        Key::ClockMayReset | Key::ReviewClock | Key::TimeSyncFailed => {
                            color::WARNING
                        }
                        _ => MUTED,
                    };
                    // The date and time rows fade out in the same place.
                    let mut layer = p.clone();
                    layer.multiply_opacity(motion.rows().cleared(motion.now));
                    layer.text(
                        row.center(),
                        Align2::CENTER_CENTER,
                        hint,
                        fit_font(p, hint, 24., row.width() - 2. * INSET),
                        color,
                    );
                }
            }
            View::Zone => {
                let p = self.scrolling_body(p, LIST);
                let scroll = app.navigation.motion.visual(editor.scroll).round();
                zones(clock.zone, locale, unix, scroll).paint(&p, self.marks(), |y, on| {
                    app.navigation.motion.switch(y, on)
                });
                self.fade_under_header(&p, LIST.top(), scroll);
            }
            View::Review => {
                let r = &editor.recovery;
                let (utc, action) = match r.phase {
                    Phase::Review(utc) => (utc, Key::SetClock),
                    Phase::Waiting { utc, .. } | Phase::Queued(utc) => (utc, Key::ClockChecking),
                    Phase::Failed(utc) => (utc, Key::Retry),
                    _ => return true,
                };
                let d = clock.local(utc);
                let zone = format!(
                    "{} {}",
                    locale.text(ZONES[clock.zone as usize].1),
                    gmt(d.offset().whole_minutes())
                );
                self.plain_row(p, 0, locale.text(Key::Date), &locale.date(d, true));
                self.plain_row(
                    p,
                    1,
                    locale.text(Key::Time),
                    &clock.localized_time(locale, d.hour(), d.minute()),
                );
                self.plain_row(p, 2, locale.text(Key::TimeZone), &zone);
                let message = if r.busy() {
                    Key::ClockChecking
                } else if r.min_ms.is_none() {
                    Key::ClockWait
                } else if !(1_577_836_800..4_102_444_800).contains(&utc) {
                    Key::ClockRange
                } else if !r.valid(utc) {
                    Key::ClockMinimum
                } else if matches!(r.phase, Phase::Failed(_)) {
                    Key::ClockFailed
                } else {
                    Key::ClockWarning
                };
                let warn = color::WARNING;
                if !r.busy() {
                    fit_label(
                        p,
                        360.,
                        465.,
                        Align2::CENTER_CENTER,
                        locale.text(message),
                        warn,
                        640.,
                    );
                }
                if message == Key::ClockMinimum {
                    let earliest = clock.local(r.min_ms.unwrap().div_ceil(60000) as i64 * 60);
                    let text = format!(
                        "{}   {}   {}",
                        locale.date(earliest, true),
                        clock.localized_time(locale, earliest.hour(), earliest.minute()),
                        gmt(earliest.offset().whole_minutes())
                    );
                    fit_label(p, 360., 520., Align2::CENTER_CENTER, &text, WHITE, 640.);
                }
                let enabled = !r.busy() && r.valid(utc);
                air_ui::widget::footer::Action {
                    text: locale.text(action),
                    kind: Button::Primary,
                    enabled,
                }
                .paint(p, settings::FOOTER);
            }
            View::Date | View::Time => {
                if matches!(
                    app.navigation.page,
                    Page::NightTime(_) | Page::Pm25Time(_) | Page::PackageTime(..)
                ) {
                    self.image(p, "confirm", 630., 30.);
                } else if editor.recovering() && view == View::Date {
                    Button::Primary.paint(
                        p,
                        Rect::from_min_size(pos2(600., 30.), vec2(90., 60.)),
                        locale.text(Key::Next),
                        true,
                    );
                } else {
                    match editor.choice(view, clock, unix) {
                        Some(Choice::Single(_)) => self.image(p, "confirm", 630., 30.),
                        Some(Choice::Fold { .. }) => {
                            self.image(p, "confirm", 630., 30.);
                            self.segments(
                                app,
                                p,
                                Segments::Occurrence,
                                editor.second_occurrence,
                                0.,
                            );
                        }
                        _ => fit_label(
                            p,
                            360.,
                            160.,
                            Align2::CENTER_CENTER,
                            locale.text(Key::SkippedTime),
                            color::WARNING,
                            640.,
                        ),
                    }
                }
                let clip = Rect::from_min_size(pos2(60., 210.), vec2(600., 420.));
                let p = p.with_clip_rect(clip);
                for y in [380., 459.] {
                    p.rect_filled(
                        Rect::from_min_size(pos2(60., y), vec2(600., 1.)),
                        0.,
                        color::variant::LINE_PICKER,
                    );
                }
                for &(field, x, _) in columns(view, clock.h24, locale) {
                    let shift = if editor.wheel == Some(field) {
                        editor.shift
                    } else {
                        0.
                    };
                    for row in -4..=4 {
                        let y = 420. + 84. * row as f32 + shift;
                        let distance = ((y - 420.) / 84.).abs();
                        if distance >= 2.6 {
                            continue;
                        }
                        let text = editor.wheel_text(field, row, locale);
                        if text.is_empty() {
                            continue;
                        }
                        let alpha = if distance <= 1. {
                            1. - 0.4 * distance
                        } else {
                            0.6 - 0.3 * (distance - 1.)
                        };
                        p.text(
                            pos2(x, y - 1.),
                            Align2::CENTER_CENTER,
                            text,
                            FontId::proportional(34. - 2. * distance),
                            Color32::from_white_alpha((alpha * 255.).round() as u8),
                        );
                    }
                    let unit = match field {
                        Field::Hour | Field::Hour12 => Key::HourShort,
                        Field::Minute => Key::MinuteShort,
                        _ => continue,
                    };
                    label(
                        &p,
                        x + 30.,
                        420.,
                        Align2::LEFT_CENTER,
                        locale.text(unit),
                        MUTED,
                    );
                }
            }
        }
        true
    }
}
