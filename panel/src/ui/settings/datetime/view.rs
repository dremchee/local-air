use super::{calendar, recovery::Phase, Choice, Segments};
use crate::datetime::{columns, gmt, Field, View, NO_CLOCK, ZONES};
use crate::locale::Key;
use crate::settings::{self, INSET, LIST, MUTED, RADIUS, SURFACE};
use crate::ui::widgets::{fit_font, fit_label, label, Button};
use crate::ui::*;

const WHITE: Color32 = Color32::WHITE;

impl Egui {
    pub(in crate::ui) fn datetime_page(&self, p: &Painter) -> bool {
        let view = match self.nav.page {
            Page::DateTime(view) => view,
            Page::NightTime(_) | Page::Pm25Time(_) => View::Time,
            _ => return false,
        };
        let clock = self.nav.screen.prefs.clock;
        let locale = self.nav.screen.prefs.locale;
        let editor = &self.nav.datetime;
        let unix = (!self.nav.screen.clock_unavailable).then_some(self.nav.screen.unix);
        let title = match view {
            View::Main => Key::DateTime,
            View::Review => Key::ReviewClock,
            View::Zone => Key::TimeZone,
            View::Date => Key::Date,
            View::Time if matches!(self.nav.page, Page::NightTime(true) | Page::Pm25Time(true)) => {
                Key::NightFrom
            }
            View::Time
                if matches!(
                    self.nav.page,
                    Page::NightTime(false) | Page::Pm25Time(false)
                ) =>
            {
                Key::NightUntil
            }
            View::Time => Key::Time,
        };
        let header = &self.fixed_header();
        if !editor.recovery.busy() {
            self.image(header, "back", 30., 30.);
        }
        fit_label(
            header,
            130.,
            60.,
            Align2::LEFT_CENTER,
            locale.text(title),
            WHITE,
            480.,
        );
        match view {
            View::Main => {
                self.switch_row(p, 0, locale.text(Key::TimeFormat24), clock.h24, true);
                self.switch_row(
                    p,
                    1,
                    locale.text(Key::SetAutomatically),
                    clock.automatic,
                    true,
                );
                let (_, city, _) = ZONES[clock.zone as usize];
                let minutes = calendar::minutes(clock.zone as usize, unix);
                let zone_label = locale.text(Key::TimeZone);
                let detail = format!("{} {}", locale.text(city), gmt(minutes));
                let notice_row = if unix.is_none() && editor.recovery.min_ms.is_some() {
                    self.option(p, settings::top(2), zone_label, locale.text(city), None);
                    self.option(
                        p,
                        settings::top(3),
                        locale.text(Key::RestoreClock),
                        "",
                        None,
                    );
                    4
                } else if clock.automatic {
                    self.plain_row(p, 2, zone_label, &detail);
                    3
                } else {
                    self.option(p, settings::top(2), zone_label, &detail, None);
                    if self.nav.screen.clock_unavailable {
                        self.plain_row(p, 3, locale.text(Key::Date), "--");
                        self.plain_row(p, 4, locale.text(Key::Time), NO_CLOCK);
                        return true;
                    }
                    let d = clock.local(self.nav.screen.unix);
                    self.option(
                        p,
                        settings::top(3),
                        locale.text(Key::Date),
                        &locale.date(d, true),
                        None,
                    );
                    self.option(
                        p,
                        settings::top(4),
                        locale.text(Key::Time),
                        &clock.localized_time(locale, d.hour(), d.minute()),
                        None,
                    );
                    5
                };
                if let Some(key) = self.nav.clock_notice() {
                    let hint = locale.text(key);
                    let row = settings::row(notice_row);
                    let color = match key {
                        Key::ClockMayReset | Key::ReviewClock | Key::TimeSyncFailed => {
                            color::WARNING
                        }
                        _ => MUTED,
                    };
                    p.text(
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
                let scroll = self.nav.motion.visual(editor.scroll).round();
                for (i, &(_, city, _)) in ZONES.iter().enumerate() {
                    let row = settings::at(settings::top(i) - scroll);
                    if row.bottom() <= 0. || row.top() >= LIST.bottom() {
                        continue;
                    }
                    let selected = i == clock.zone as usize;
                    p.rect_filled(row, RADIUS, if selected { ACCENT } else { SURFACE });
                    let color = if selected { BACKGROUND } else { WHITE };
                    let offset = gmt(calendar::minutes(i, unix));
                    let detail_width = p
                        .layout_no_wrap(
                            offset.clone(),
                            FontId::proportional(air_ui::text::LABEL),
                            color,
                        )
                        .size()
                        .x;
                    fit_label(
                        &p,
                        row.left() + INSET,
                        row.center().y,
                        Align2::LEFT_CENTER,
                        locale.text(city),
                        color,
                        row.width() - 3. * INSET - detail_width,
                    );
                    label(
                        &p,
                        row.right() - INSET,
                        row.center().y,
                        Align2::RIGHT_CENTER,
                        &offset,
                        color,
                    );
                }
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
                Button::Primary.paint(p, settings::row(5), locale.text(action), enabled);
            }
            View::Date | View::Time => {
                if matches!(self.nav.page, Page::NightTime(_) | Page::Pm25Time(_)) {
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
                            self.segments(p, Segments::Occurrence, editor.second_occurrence, 0.);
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
