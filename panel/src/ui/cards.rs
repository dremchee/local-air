//! Status header, quick buttons and the five sensor cards.
use super::*;
use air_ui::widget::{reading::Size, Reading};

impl Egui {
    pub(super) fn header(&self, p: &Painter) {
        let white = Color32::WHITE;
        if self.link == Link::Online(None) {
            // The driver reported association without a usable signal reading.
            let icon = &self.icons[self.wifi_icon];
            p.image(
                icon.id(),
                Rect::from_min_size(pos2(24., 24.), icon.size_vec2()),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                color::STATUS_ICON,
            );
        } else {
            self.image(p, self.wifi_icon, 24., 24.);
        }
        self.image(p, "battery-frame", 643., 24.);
        let mut right = 633.;
        if self.supply == Some(system::Supply::Charging) {
            self.image(p, "battery_charging", 617., 25.);
            right -= 26.;
        }
        if let Some(battery) = self.battery {
            if self.nav.screen.prefs.percent {
                p.text(
                    pos2(right, 36.),
                    Align2::RIGHT_CENTER,
                    format!("{battery}%"),
                    FontId::proportional(air_ui::text::LABEL),
                    white,
                );
            }
            if battery > 0 {
                p.rect_filled(
                    Rect::from_min_size(pos2(648., 29.), vec2(battery.min(100) as f32 * 0.4, 14.)),
                    3.,
                    if self.supply == Some(system::Supply::Charging) {
                        color::CHARGING
                    } else {
                        white
                    },
                );
            }
        } else {
            // Distinguish an unavailable reading from a measured 0%.
            p.rect_filled(
                Rect::from_center_size(pos2(668., 36.), vec2(16., 3.)),
                1.,
                white,
            );
        }
        let selected = self.nav.motion.dot(self.nav.page.home_index());
        let first = if self.nav.has_summary() { -1 } else { 0 };
        let last = 1 + self.nav.packages.carousel_len() as i8;
        let middle = f32::from(first + last) / 2.;
        for index in first..=last {
            let x = 360. + 18. * (index as f32 - middle);
            let weight = (1. - (index as f32 - selected).abs()).max(0.);
            p.circle_filled(
                pos2(x, 36.),
                5.,
                Color32::from_white_alpha((76. + 166. * weight) as u8),
            );
        }
        if self.nav.page == Page::Summary {
            return;
        }
        p.text(
            pos2(66., 36.),
            Align2::LEFT_CENTER,
            self.header_clock(),
            FontId::proportional(air_ui::text::LABEL),
            white,
        );
    }

    pub(super) fn display_time(&self) -> Option<time::OffsetDateTime> {
        let screen = &self.nav.screen;
        if screen.clock_unavailable {
            return None;
        }
        if self.simulated && self.nav.forecast.demo_clock().is_none() {
            time::OffsetDateTime::from_unix_timestamp(self.now_ms.div_euclid(1000)).ok()
        } else {
            Some(screen.prefs.clock.local(screen.unix))
        }
    }

    pub(super) fn header_clock(&self) -> String {
        let Some(local) = self.display_time() else {
            return crate::datetime::NO_CLOCK.into();
        };
        let prefs = &self.nav.screen.prefs;
        prefs
            .clock
            .localized_time(prefs.locale, local.hour(), local.minute())
    }
    pub(super) fn quick_buttons(&self, p: &Painter, dx: f32) {
        if self.package_quick_buttons(p, dx) {
            return;
        }
        let icon = if self.link == Link::NoAddress {
            "quick-wifi-alert"
        } else {
            "quick-wifi"
        };
        let (wifi, settings) = (nav::QUICK_WIFI.icon, nav::QUICK_SETTINGS.icon);
        self.image(p, icon, wifi.x + dx, wifi.y);
        self.image(p, "quick-settings", settings.x + dx, settings.y);
        self.quick_light(p, dx, false);
    }
    pub(super) fn preparing_spinner(&self, i: usize) -> bool {
        let value = &self.values[i];
        value.remaining_ms.is_none()
            && value.state == "preparing"
            && !(i == 1 && self.nav.tvoc.initializing)
    }

    pub(super) fn sensors(&self, painter: &Painter, dx: f32) -> Vec<Pos2> {
        let mut spinners = Vec::new();
        let progress = self.nav.motion.card();
        // A tap swaps readings in place: the old one lifts and fades out,
        // then the new one rises into its place. Bars blend their colors.
        let ease = |t: f32| {
            let t = t.clamp(0., 1.);
            1. - (1. - t).powi(3)
        };
        let out = ease(progress / 0.45);
        let into = ease((progress - 0.4) / 0.6);
        let before = (self.nav.selected as i32 - self.nav.motion.card_step).rem_euclid(5) as usize;
        let mut cards = Vec::new();
        for (offset, x, y) in std::iter::once((0, 30., 100.)).chain(CARDS) {
            let i = (self.nav.selected + offset) % 5;
            let old = (before + offset) % 5;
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
                    Rect::from_min_max(pos2(dx, 430.), pos2(dx + 720., 720.))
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
            let locale = self.nav.screen.prefs.locale;
            let name = locale.text(NAMES[i]);
            let unit = self.nav.screen.prefs.units.localized_label(i, locale);
            let value = &self.values[i];
            let (bar, message) = value
                .value
                .map(|v| quality::grade(KEYS[i], v, self.nav.screen.prefs.units.china))
                .unwrap_or((color::READING_INACTIVE, value.message()));
            let active = !value.display.is_empty();
            let tvoc_init = i == 1 && self.nav.tvoc.initializing;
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
                subscript: (i == 2).then_some("2"),
                value: val,
                unit,
                active,
            }
            .paint(p, x, y);
            let (label, digits, unit_rect) = (placed.name, placed.value, placed.unit);
            if !big {
                let left = label.right() + if i == 2 { 34. } else { 20. };
                if let Some(ms) = value.remaining_ms {
                    let timer = crate::app::measurements::countdown(ms);
                    p.text(
                        pos2(left, y + 15.),
                        Align2::LEFT_CENTER,
                        &timer,
                        widgets::fit_font(p, &timer, 24., x + 315. - left),
                        grey,
                    );
                } else if current && self.preparing_spinner(i) {
                    spinners.push(pos2(left + 10., y + 15.));
                }
            }
            if big {
                if progress >= 1. && current {
                    let bounds = Rect::from_min_max(
                        pos2(digits.left() - dx, 172.),
                        pos2((unit_rect.right() - dx).min(585.), 313.),
                    );
                    self.nav.reading_bounds.set(Some((i, bounds)));
                }
                if current {
                    self.image(
                        still,
                        "button_history",
                        x + 580.,
                        self.nav.history_button_y(),
                    );
                }
                if let (Some(indices), Some(index)) =
                    (self.nav.indices, history::Index::for_card(i))
                {
                    self.secondary_reading(p, x, index, indices.get(index));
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
                    pos2(x + 4., 359.),
                    Align2::LEFT_CENTER,
                    &caption,
                    widgets::fit_font(p, &caption, 30., if tvoc_init { 596. } else { 652. }),
                    if active { white } else { grey },
                );
                if tvoc_init {
                    let left = bounds.right().round() + 20.;
                    self.image(p, "tvoc_about", left, 341.);
                    if progress >= 1. && current {
                        self.nav.tvoc.help.set(Some(
                            Rect::from_min_size(pos2(left - dx, 341.), vec2(36., 36.)).expand(20.),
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

    pub(super) fn preparing_icons(&self, p: &Painter, centers: &[Pos2], dx: f32) {
        if centers.is_empty() {
            return;
        }
        let p = p.with_clip_rect(Rect::from_min_size(pos2(dx, 430.), vec2(720., 290.)));
        for &center in centers {
            self.spinner(&p, center + vec2(dx, 0.), "refresh", 20., 2000);
        }
    }
}
