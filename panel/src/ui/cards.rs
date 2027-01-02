//! Status header, quick buttons and the five sensor cards.
use super::*;
use air_ui::widget::{reading::Size, Reading};

impl Egui {
    pub(super) fn header(&self, app: &App, p: &Painter) {
        let white = Color32::WHITE;
        if app.connectivity.link.link == Link::Online(None) {
            // The driver reported association without a usable signal reading.
            let icon = &self.icons[app.connectivity.link.icon];
            p.image(
                icon.id(),
                Rect::from_min_size(pos2(24., 24.), icon.size_vec2()),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                color::STATUS_ICON,
            );
        } else {
            self.image(p, app.connectivity.link.icon, 24., 24.);
        }
        air_ui::widget::Battery {
            frame: self.icon("battery-frame"),
            bolt: self.icon("battery_charging"),
            level: app.battery,
            charging: app.supply == Some(system::Supply::Charging),
            percent: app.screen.prefs.percent,
        }
        .paint(p);
        let notice = app.update_notice();
        if let Some(area) = notice {
            let bounds = Rect::from(area).shrink2(vec2(0., 10.));
            let label = app.screen.prefs.locale.text(Key::OtaReady);
            let ink = color::SUCCESS;
            p.rect_filled(bounds, 26., ink.gamma_multiply(0.15));
            p.text(
                bounds.center() - vec2(10., 0.),
                Align2::CENTER_CENTER,
                label,
                widgets::fit_font(p, label, 25., bounds.width() - 52.),
                ink,
            );
            let tip = bounds.right_center() - vec2(17., 0.);
            p.add(egui::Shape::line(
                vec![tip - vec2(7., 7.), tip, tip - vec2(7., -7.)],
                egui::Stroke::new(3_f32, ink),
            ));
        } else {
            air_ui::widget::PageDots {
                first: app.first_home(),
                last: 1,
                selected: app.navigation.motion.dot(app.navigation.page.home_index()),
            }
            .paint(p);
        }
        if matches!(app.navigation.page, Page::Summary | Page::AddonHome(_)) {
            return;
        }
        let clock = self.header_clock(app);
        let font = match notice {
            Some(area) => widgets::fit_font(p, &clock, air_ui::text::LABEL, area.min.x - 76.),
            None => FontId::proportional(air_ui::text::LABEL),
        };
        p.text(pos2(66., 36.), Align2::LEFT_CENTER, clock, font, white);
    }

    pub(super) fn display_time(&self, app: &App) -> Option<time::OffsetDateTime> {
        let screen = &app.screen;
        if screen.clock_unavailable {
            return None;
        }
        if app.station.simulated && app.forecast.demo_clock().is_none() {
            time::OffsetDateTime::from_unix_timestamp(app.station.now_ms.div_euclid(1000)).ok()
        } else {
            Some(screen.prefs.clock.local(screen.unix))
        }
    }

    pub(super) fn header_clock(&self, app: &App) -> String {
        let Some(local) = self.display_time(app) else {
            return crate::datetime::NO_CLOCK.into();
        };
        let prefs = &app.screen.prefs;
        prefs
            .clock
            .localized_time(prefs.locale, local.hour(), local.minute())
    }
    /// The time and the date as the owner reads them, none without a clock.
    pub fn clock_texts(&self, app: &App) -> Option<(String, String)> {
        let date = app.screen.prefs.locale.date(self.display_time(app)?, false);
        Some((self.header_clock(app), date))
    }
    pub(super) fn quick_buttons(&self, app: &App, p: &Painter, dx: f32) {
        let icon = if app.connectivity.link.link == Link::NoAddress {
            "quick-wifi-alert"
        } else {
            "quick-wifi"
        };
        let (wifi, settings) = (nav::QUICK_WIFI.icon, nav::QUICK_SETTINGS.icon);
        self.image(p, icon, wifi.x + dx, wifi.y);
        self.image(p, "quick-settings", settings.x + dx, settings.y);
        self.quick_light(app, p, dx, false);
    }
    pub(super) fn preparing_spinner(&self, app: &App, i: usize) -> bool {
        let value = &app.station.values[i];
        value.remaining_ms.is_none()
            && value.state == "preparing"
            && !(SENSORS[i] == Sensor::Tvoc && app.sensors.tvoc.initializing)
    }

    pub(super) fn sensors(&self, app: &App, painter: &Painter, dx: f32) -> Vec<Pos2> {
        let mut spinners = Vec::new();
        let progress = app.navigation.motion.card();
        // A tap swaps readings in place: the old one lifts and fades out,
        // then the new one rises into its place. Bars blend their colors.
        let ease = |t: f32| {
            let t = t.clamp(0., 1.);
            1. - (1. - t).powi(3)
        };
        let out = ease(progress / 0.45);
        let into = ease((progress - 0.4) / 0.6);
        let before = (app.navigation.selected as i32 - app.navigation.motion.card_step)
            .rem_euclid(5) as usize;
        let mut cards = Vec::new();
        let prefs = &app.screen.prefs;
        let dy = prefs.cards_shift();
        let layout = |selected| {
            std::iter::once((selected, 30., 100. + dy)).chain(prefs.small_cards(selected))
        };
        let current = app.navigation.selected;
        let previous = if progress < 1. { before } else { current };
        for (offset, ((i, x, y), (old, _, _))) in layout(current).zip(layout(previous)).enumerate()
        {
            let lift = if offset == 0 { 12. } else { 6. };
            if progress < 1. && old != i {
                cards.push((
                    offset,
                    old,
                    x,
                    y,
                    -lift * out,
                    1. - out,
                    1. - progress,
                    false,
                ));
                cards.push((offset, i, x, y, lift * (1. - into), into, progress, true));
            } else {
                cards.push((offset, i, x, y, 0., 1., 1., true));
            }
        }
        let white = Color32::WHITE;
        let grey = color::MUTED;
        // The history button stays still while the readings change.
        let still = painter;
        for (offset, i, x, y, shift, opacity, blend, current) in cards {
            let big = offset == 0;
            let mut painter = painter.clone();
            if !big {
                painter.set_clip_rect(
                    Rect::from_min_max(pos2(dx, 430. + dy), pos2(dx + 720., 720.))
                        .intersect(painter.clip_rect()),
                );
            }
            let mut bar_painter = painter.clone();
            if blend < 1. {
                bar_painter.multiply_opacity(blend);
            }
            if opacity < 1. {
                painter.multiply_opacity(opacity);
            }
            let (x, bar_y, y) = (x + dx, y, y + shift);
            let p = &painter;
            let locale = app.screen.prefs.locale;
            let name = locale.text(crate::sensor::name(crate::SENSORS[i]));
            let unit = app.screen.prefs.units.localized_label(SENSORS[i], locale);
            let value = &app.station.values[i];
            let (bar, message) = value
                .value
                .map(|v| quality::grade(KEYS[i], v, app.screen.prefs.units.china))
                .unwrap_or((color::READING_INACTIVE, value.message()));
            let active = !value.display.is_empty();
            let tvoc_init = SENSORS[i] == Sensor::Tvoc && app.sensors.tvoc.initializing;
            let val = if active {
                value.display.as_str()
            } else if !tvoc_init && value.state == "preparing" {
                "0"
            } else {
                "--"
            };
            let placed = Reading {
                size: if big { Size::Large } else { Size::Small },
                name,
                subscript: SENSORS[i].formula().map(|(_, sub)| sub),
                value: val,
                unit,
                active,
            }
            .paint(p, x, y);
            let (label, digits, unit_rect) = (placed.name, placed.value, placed.unit);
            if !big {
                let left = label.right()
                    + if SENSORS[i].formula().is_some() {
                        34.
                    } else {
                        20.
                    };
                if let Some(ms) = value.remaining_ms {
                    let timer = crate::app::measurements::countdown(ms);
                    p.text(
                        pos2(left, y + 15.),
                        Align2::LEFT_CENTER,
                        &timer,
                        widgets::fit_font(p, &timer, 24., x + 315. - left),
                        grey,
                    );
                } else if current && self.preparing_spinner(app, i) {
                    spinners.push(pos2(left + 10., y + 15.));
                }
            }
            if big {
                if progress >= 1. && current {
                    let bounds = Rect::from_min_max(
                        pos2(digits.left() - dx, 172. + dy),
                        pos2((unit_rect.right() - dx).min(585.), 313. + dy),
                    );
                    app.navigation.reading_bounds.set(Some((i, bounds.into())));
                }
                if current {
                    self.image(still, "button_history", x + 580., app.history_button_y());
                }
                if let (Some(indices), Some(index)) =
                    (app.sensors.indices, history::Index::for_card(i))
                {
                    self.secondary_reading(app, p, x, index, indices.get(index));
                }
                let caption = value.card_message(
                    locale,
                    if tvoc_init {
                        Key::SensorResetRunning
                    } else {
                        message
                    },
                );
                let bounds = p.text(
                    pos2(x + 4., 359. + dy),
                    Align2::LEFT_CENTER,
                    &caption,
                    widgets::fit_font(p, &caption, 30., if tvoc_init { 596. } else { 652. }),
                    if active { white } else { grey },
                );
                if tvoc_init {
                    let left = bounds.right().round() + 20.;
                    self.image(p, "tvoc_about", left, 341. + dy);
                    if progress >= 1. && current {
                        app.sensors.tvoc.help.set(Some(
                            Rect::from_min_size(pos2(left - dx, 341. + dy), vec2(36., 36.))
                                .expand(20.)
                                .into(),
                        ));
                    }
                }
            }
            Reading::bar(
                &bar_painter,
                if big { Size::Large } else { Size::Small },
                x,
                bar_y,
                bar,
            );
        }
        spinners
    }

    pub(super) fn preparing_icons(&self, app: &App, p: &Painter, centers: &[Pos2], dx: f32) {
        if centers.is_empty() {
            return;
        }
        let p = p.with_clip_rect(Rect::from_min_size(pos2(dx, 430.), vec2(720., 290.)));
        for &center in centers {
            self.spinner(app, &p, center + vec2(dx, 0.), "refresh", 20., 2000);
        }
    }
}
