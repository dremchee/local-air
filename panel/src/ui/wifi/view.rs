use crate::locale::{Key, Locale};
use crate::settings::{self, INSET, MUTED, RADIUS, TILE};
use crate::ui::widgets::{fit_label, label, Button, BLUE};
use crate::ui::*;
use crate::wifi::{Keyboard, KeyboardKey, Row, Security, View, OPTIONS};

const WHITE: Color32 = Color32::WHITE;

// Signal quality in words, with the scanned level when known.
fn signal(net: &crate::wifi::Network, locale: Locale) -> String {
    let word = locale.text(match net.signal {
        4.. => Key::SignalExcellent,
        3 => Key::SignalGood,
        2 => Key::SignalFair,
        _ => Key::SignalWeak,
    });
    match net.level {
        Some(dbm) => format!("{word} · −{} {}", dbm.unsigned_abs(), locale.text(Key::Dbm)),
        None => word.to_owned(),
    }
}

fn bounds(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

fn elide(p: &Painter, s: &str, width: f32) -> String {
    let fits = |t: String| {
        (p.layout_no_wrap(t.clone(), FontId::proportional(30.), WHITE)
            .size()
            .x
            <= width)
            .then_some(t)
    };
    if let Some(t) = fits(s.to_owned()) {
        return t;
    }
    // Rows repaint every frame while the list scrolls, so search the cut with
    // O(log n) layouts instead of shortening one character at a time.
    let ends: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
    let (mut keep, mut over) = (0, ends.len());
    while over - keep > 1 {
        let mid = (keep + over) / 2;
        if fits(format!("{}…", &s[..ends[mid]])).is_some() {
            keep = mid;
        } else {
            over = mid;
        }
    }
    format!("{}…", &s[..ends[keep]])
}

fn key_label(p: &Painter, center: Pos2, w: f32, text: &str, color: Color32) {
    let width = p
        .layout_no_wrap(text.to_owned(), FontId::proportional(30.), color)
        .size()
        .x;
    let size = (30. * (w - 18.) / width.max(1.)).clamp(20., 30.);
    p.text(
        center,
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}

fn password_title(locale: Locale, ssid: &str) -> String {
    locale.text(Key::PasswordForNetwork).replace("{}", ssid)
}

#[test]
fn wifi_title_localizes_around_literal_ssids() {
    let ssid = "Отмена {}";
    for locale in Locale::ALL {
        assert!(password_title(locale, ssid).contains(ssid));
    }
    assert_eq!(password_title(Locale::En, ssid), "Password for “Отмена {}”");
    assert_eq!(password_title(Locale::Ru, ssid), "Пароль «Отмена {}»");
}

fn input_field(p: &Painter, k: &Keyboard, secret: bool, placeholder: &str, show_caret: bool) {
    let field = p.with_clip_rect(bounds(160., 140., 400., 55.));
    let layout = |s: String| field.layout_no_wrap(s, FontId::proportional(30.), WHITE);
    let mut stops = k.stops.borrow_mut();
    stops.clear();
    let masked = secret && !k.reveal;
    let mut width = 0.;
    let mut cursor_x = 0.;
    // Only measure individual glyphs. Masked input never enters the font cache.
    for (i, c) in k.text().char_indices() {
        stops.push((i, width));
        if i == k.cursor {
            cursor_x = width;
        }
        width += if masked {
            22.
        } else {
            layout(c.to_string()).size().x + 1.
        };
    }
    stops.push((k.text().len(), width));
    if k.cursor == k.text().len() {
        cursor_x = width;
    }
    let left = if k.text().is_empty() {
        label(
            &field,
            360.,
            166.,
            Align2::CENTER_CENTER,
            placeholder,
            MUTED,
        );
        (360. - layout(placeholder.into()).size().x / 2. - 6.).max(162.)
    } else if width <= 392. {
        k.offset.set(0.);
        360. - width / 2.
    } else {
        // Keep a character of context on both sides when editing a long value.
        let offset = k
            .offset
            .get()
            .clamp(cursor_x - 360., cursor_x - 32.)
            .clamp(0., width - 392.);
        k.offset.set(offset);
        164. - offset
    };
    for (_, x) in stops.iter_mut() {
        *x += left;
    }
    for (c, &(_, x)) in k.text().chars().zip(stops.iter()) {
        if !(110.0..560.).contains(&x) {
            continue;
        }
        if masked {
            field.circle_filled(pos2(x + 11., 166.), 6., WHITE);
        } else {
            let g = layout(c.to_string());
            field.galley(pos2(x, 166. - g.size().y / 2.), g, WHITE);
        }
    }
    if show_caret {
        field.rect_filled(
            bounds((left + cursor_x).round() - 1., 147., 3., 38.),
            1.,
            BLUE,
        );
    }
}

impl Egui {
    pub(in crate::ui) fn wifi_page(&self, p: &Painter) -> bool {
        let Page::Wifi(view) = self.nav.page else {
            return false;
        };
        let e = &self.nav.wifi;
        let locale = self.nav.screen.prefs.locale;
        let title = match view {
            View::List if e.setup.is_some() => locale.text(Key::ChooseWifi).into(),
            View::List => "Wi-Fi".into(),
            View::Security => locale.text(Key::Security).into(),
            View::Name => locale.text(Key::EnterNetworkName).into(),
            View::Password => {
                let base = p
                    .layout_no_wrap(password_title(locale, ""), FontId::proportional(30.), WHITE)
                    .size()
                    .x;
                password_title(locale, &elide(p, &e.selected.ssid, 540. - base))
            }
            View::Details if e.details_page() => elide(p, &e.selected.ssid, 560.),
            View::Details | View::Confirm | View::Error => {
                self.wifi_dialog(p, view);
                return true;
            }
        };
        let header = &self.fixed_header();
        self.back(header, 30., self.nav.page.keyboard());
        if matches!(view, View::List | View::Security) && e.setup.is_some() {
            header.text(
                pos2(120., 60.),
                Align2::LEFT_CENTER,
                &title,
                crate::ui::widgets::fit_font(header, &title, 40., 490.),
                WHITE,
            );
        } else {
            label(header, 130., 60., Align2::LEFT_CENTER, &title, WHITE);
        }
        match view {
            View::List => {
                if e.setup.is_some() {
                    let (button, action) = if e.joining() {
                        (Button::Secondary, Key::WifiReconnecting)
                    } else if e.failed_scan() {
                        (Button::Primary, Key::Skip)
                    } else if e.networks.iter().any(|n| n.connected && !n.no_address) {
                        (Button::Primary, Key::Next)
                    } else {
                        (Button::Secondary, Key::Skip)
                    };
                    button.paint(
                        header,
                        settings::GUIDE_FOOTER,
                        locale.text(action),
                        !e.busy() || e.scanning(),
                    );
                }
                self.wifi_list(p);
            }
            View::Security => {
                Button::Primary.paint(
                    p,
                    settings::GUIDE_FOOTER,
                    locale.text(if e.selected.security == Security::Open {
                        Key::Join
                    } else {
                        Key::Next
                    }),
                    true,
                );
                for (i, mode) in OPTIONS.iter().enumerate() {
                    let name = mode.label(locale);
                    let row = settings::row(i);
                    if mode.supported() {
                        self.option(p, row.top(), name, "", Some(*mode == e.selected.security));
                    } else {
                        p.rect_filled(row, RADIUS, TILE);
                        let detail = locale.text(Key::Unavailable);
                        let detail_width = p
                            .layout_no_wrap(detail.to_owned(), FontId::proportional(30.), MUTED)
                            .size()
                            .x;
                        let y = row.center().y;
                        fit_label(
                            p,
                            row.left() + INSET,
                            y,
                            Align2::LEFT_CENTER,
                            name,
                            MUTED,
                            row.width() - 3. * INSET - detail_width,
                        );
                        label(
                            p,
                            row.right() - INSET,
                            y,
                            Align2::RIGHT_CENTER,
                            detail,
                            MUTED,
                        );
                    }
                }
            }
            View::Name | View::Password => self.wifi_keyboard(p, view == View::Password),
            View::Details => self.wifi_details(p),
            _ => unreachable!(),
        }
        true
    }

    // The network the panel is on: state, address, signal and security,
    // with Forget at the bottom when the network is saved.
    fn wifi_details(&self, p: &Painter) {
        let e = &self.nav.wifi;
        let net = &e.selected;
        let locale = self.nav.screen.prefs.locale;
        let address = net.address.map(|ip| ip.to_string());
        let rows = [
            (
                Key::DiagnosticStatus,
                Some(e.message(View::Details, locale).to_owned()),
            ),
            (Key::IpAddress, address.filter(|_| net.connected)),
            (Key::Signal, net.connected.then(|| signal(net, locale))),
            (Key::Security, Some(net.security.label(locale).to_owned())),
        ];
        for (i, (key, value)) in rows.into_iter().enumerate() {
            let row = settings::row(i);
            let y = row.center().y;
            p.rect_filled(row, RADIUS, TILE);
            fit_label(
                p,
                row.left() + INSET,
                y,
                Align2::LEFT_CENTER,
                locale.text(key),
                WHITE,
                250.,
            );
            let right = row.right() - INSET;
            match (key, value) {
                (_, Some(value)) => {
                    fit_label(p, right, y, Align2::RIGHT_CENTER, &value, MUTED, 360.)
                }
                _ => label(p, right, y, Align2::RIGHT_CENTER, "—", MUTED),
            }
        }
        if net.saved && !e.read_only {
            Button::Primary.paint(
                p,
                settings::GUIDE_FOOTER,
                locale.text(Key::ForgetNetwork),
                !e.busy(),
            );
        }
    }

    fn wifi_list(&self, p: &Painter) {
        let e = &self.nav.wifi;
        let locale = self.nav.screen.prefs.locale;
        if e.scanning() && e.networks.is_empty() && e.pull.is_none() {
            if e.setup.is_some() {
                self.spinner(p, pos2(360., 324.), "loading", 72., 2000);
                fit_label(
                    p,
                    360.,
                    416.,
                    Align2::CENTER_CENTER,
                    locale.text(Key::SearchingWifi),
                    WHITE,
                    settings::WIDTH,
                );
            } else {
                self.loading_indicator(p);
            }
            return;
        }
        if e.setup.is_some() && e.failed_scan() {
            self.dialog_message(
                p,
                Dialog::Wifi,
                locale.text(Key::WifiScanFailed),
                locale.text(Key::WifiSetupLater),
            );
            Button::Secondary.paint(p, super::RETRY_SCAN, locale.text(Key::RetryWifiScan), true);
            return;
        }
        let hidden = e.joining() && e.hidden;
        if hidden || (e.scanning() && e.pull.is_none()) {
            self.connecting_indicator(&self.fixed_header(), pos2(650., 60.))
        }
        let list = e.list_bounds();
        // Like the header, the fixed footer overlays the scrolling rows.
        // Only the visible list participates in touch and scroll limits.
        let p = &self.scrolling_body(p, settings::LIST);
        if e.scanning() && e.pull.is_some() {
            let y = list.top() - super::REFRESH_ROW / 2. - e.scroll.round();
            self.spinner(
                &p.with_clip_rect(list),
                pos2(360., y),
                "loading_small",
                44.,
                2000,
            );
        }
        for i in 0..e.rows() {
            let row = settings::at(settings::top(i) - e.scroll.round());
            if row.bottom() <= 0. || row.top() >= settings::LIST.bottom() {
                continue;
            }
            let y = row.center().y;
            let icon_x = row.left() + INSET;
            let name_x = icon_x + 64.;
            let status_x = row.right() - INSET;
            let net = match e.row(i) {
                Some(Row::Network(n)) => &e.networks[n],
                Some(Row::Other) => {
                    p.rect_filled(row, RADIUS, TILE);
                    if e.setup.is_some() {
                        let center = pos2(icon_x + 16., y);
                        for axis in [vec2(12., 0.), vec2(0., 12.)] {
                            p.line_segment([center - axis, center + axis], (3., WHITE));
                        }
                    }
                    fit_label(
                        p,
                        name_x,
                        y,
                        Align2::LEFT_CENTER,
                        locale.text(Key::OtherNetwork),
                        WHITE,
                        status_x - name_x,
                    );
                    continue;
                }
                Some(Row::Heading) => {
                    fit_label(
                        p,
                        icon_x,
                        row.bottom() - 16.,
                        Align2::LEFT_BOTTOM,
                        locale.text(Key::SavedNetworks),
                        MUTED,
                        row.width() - 2. * INSET,
                    );
                    continue;
                }
                None => break,
            };
            p.rect_filled(row, RADIUS, TILE);
            if net.away {
                // Known but not heard: the full icon, dimmed.
                let lock = if net.security == Security::Open {
                    "unlock"
                } else {
                    "lock"
                };
                let icon = &self.icons[&format!("signal_{lock}_4")];
                p.image(
                    icon.id(),
                    Rect::from_min_size(pos2(icon_x, y - 12.), icon.size_vec2()),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::from_gray(90),
                );
                label(
                    p,
                    name_x,
                    y,
                    Align2::LEFT_CENTER,
                    &elide(p, &net.ssid, status_x - name_x - 86.),
                    WHITE,
                );
                if e.joining() && net.ssid == e.selected.ssid {
                    self.connecting_indicator(p, pos2(status_x - 22., y));
                }
                continue;
            }
            let state = if net.security == Security::Open {
                "unlock"
            } else {
                "lock"
            };
            self.image(
                p,
                &format!("signal_{state}_{}", net.signal.clamp(1, 4)),
                icon_x,
                y - 12.,
            );
            label(
                p,
                name_x,
                y,
                Align2::LEFT_CENTER,
                &elide(p, &net.ssid, status_x - name_x - 86.),
                WHITE,
            );
            if e.joining() && net.ssid == e.selected.ssid {
                self.connecting_indicator(p, pos2(status_x - 22., y));
            } else if net.connected && net.no_address {
                self.image(p, "state_unusable", status_x - 4., y - 14.);
            } else if net.connected {
                self.image(p, "state_connected", status_x - 32., y - 12.);
            }
        }
        self.fade_under_header(p, list.top(), e.scroll);
        if e.setup.is_some() && e.limit() > 0. {
            self.fade_above_footer(p, list.bottom(), e.limit() - e.scroll);
        }
    }

    fn wifi_dialog(&self, p: &Painter, view: View) {
        let e = &self.nav.wifi;
        let locale = self.nav.screen.prefs.locale;
        let title = if e.selected.ssid.is_empty() {
            "Wi-Fi"
        } else {
            &e.selected.ssid
        };
        let message = e.message(view, locale);
        let icon = match (view, e.failure) {
            (View::Confirm, _) => Dialog::Warning,
            (View::Error, Some(crate::wifi::Failure::Timeout)) => Dialog::Timeout,
            _ => Dialog::Wifi,
        };
        self.dialog_message(p, icon, &elide(p, title, 540.), message);
        let (left, right) = e.button_keys(view);
        let width = if right.is_some() { 270. } else { 600. };
        for (x, key) in [(60., Some(left)), (390., right)] {
            if let Some(key) = key {
                // Forgetting is the main action when it stands on the right.
                let style = match key {
                    Key::Cancel => Button::Secondary,
                    Key::Forget | Key::ForgetNetwork if x < 390. => Button::Secondary,
                    Key::Retry if right == Some(Key::NewPassword) => Button::Secondary,
                    _ => Button::Primary,
                };
                style.paint(
                    p,
                    bounds(x, crate::ui::widgets::DIALOG_BUTTONS, width, 80.),
                    locale.text(key),
                    !e.busy(),
                );
            }
        }
    }

    fn wifi_keyboard(&self, p: &Painter, secret: bool) {
        let e = &self.nav.wifi;
        let locale = self.nav.screen.prefs.locale;
        let k = &e.keyboard;
        let valid = k.valid(secret);
        self.input_keyboard(
            p,
            k,
            secret,
            locale.text(if secret {
                Key::Password
            } else {
                Key::NetworkName
            }),
            locale.text(if secret { Key::Join } else { Key::Next }),
            valid,
        );
        if secret && !valid && !k.text().is_empty() {
            p.text(
                pos2(360., 231.),
                Align2::CENTER_CENTER,
                locale.text(Key::PasswordHint),
                FontId::proportional(22.),
                MUTED,
            );
        }
    }

    pub(in crate::ui) fn input_keyboard(
        &self,
        p: &Painter,
        k: &Keyboard,
        secret: bool,
        placeholder: &str,
        submit: &str,
        valid: bool,
    ) {
        let locale = self.nav.screen.prefs.locale;
        input_field(p, k, secret, placeholder, self.nav.motion.caret_visible());
        p.rect_filled(
            bounds(160., 197., 400., 2.),
            1.,
            Color32::from_white_alpha(153),
        );
        if secret {
            self.image(
                p,
                if k.reveal {
                    "echomode_normal"
                } else {
                    "echomode_passwd"
                },
                598.,
                153.,
            );
        }
        let mut preview = None;
        k.layout(|key, r| {
            let active = k.pressed == Some(key) && (key != KeyboardKey::Submit || valid);
            let bright =
                key == KeyboardKey::Shift && k.upper || key == KeyboardKey::Accent && k.accents;
            self.keycap(p, r, active, bright);
            let c = r.center();
            match key {
                KeyboardKey::Char(ch) => {
                    let lower = matches!(ch, 'y' | 'g' | 'q' | 'p');
                    if active && k.number_pad.is_none() && (!secret || k.reveal) {
                        preview = Some((ch, c, lower));
                    } else {
                        p.text(
                            pos2(c.x, c.y - if lower { 4. } else { 0. }),
                            Align2::CENTER_CENTER,
                            ch.to_string(),
                            FontId::proportional(if ch.is_ascii_digit() { 34. } else { 36. }),
                            WHITE,
                        );
                    }
                }
                KeyboardKey::Delete => self.backspace_icon(p, r),
                KeyboardKey::Shift => self.image(
                    p,
                    if k.upper { "key_upper" } else { "key_lower" },
                    c.x - 13.5,
                    c.y - 12.,
                ),
                KeyboardKey::Language => key_label(p, c, r.width(), k.language.code(), WHITE),
                KeyboardKey::Accent => {
                    key_label(p, c, r.width(), if k.accents { "abc" } else { "áé" }, WHITE)
                }
                KeyboardKey::Symbols => key_label(
                    p,
                    c,
                    r.width(),
                    if !k.symbols {
                        "#+="
                    } else if k.language == crate::keyboard::Layout::Ru {
                        "абв"
                    } else {
                        "abc"
                    },
                    WHITE,
                ),
                KeyboardKey::Space => key_label(p, c, r.width(), locale.text(Key::Space), WHITE),
                KeyboardKey::Submit => {
                    key_label(p, c, 134., submit, if valid { WHITE } else { MUTED })
                }
            }
        });
        if let Some((ch, c, lower)) = preview {
            let (image, dx) = match c.x {
                x if x < 60. => ("enlarge_left", 15.),
                x if x > 660. => ("enlarge_right", -15.),
                _ => ("enlarge_mid", 0.),
            };
            self.image(p, image, c.x + dx - 46., c.y - 162.);
            p.text(
                pos2(c.x + dx, c.y - 106. - if lower { 15. } else { 0. }),
                Align2::CENTER_CENTER,
                ch.to_string(),
                FontId::proportional(72.),
                WHITE,
            );
        }
    }
}

#[test]
fn keyboard_font_covers_uppercase_and_diacritics() {
    use crate::keyboard::{keys, Layout};
    let mut ui = crate::Egui::new().unwrap();
    ui.render(&mut vec![[0; 4]; crate::SIDE * crate::SIDE])
        .unwrap();
    let mut missing = std::collections::BTreeSet::new();
    for layout in Layout::ALL {
        for upper in [false, true] {
            for accents in [false, true] {
                keys(layout, upper, false, accents, true, |key, _| {
                    if let KeyboardKey::Char(c) = key {
                        // egui reports false for its own replacement glyph ('?' in Roboto).
                        if c != '?'
                            && !ui
                                .ctx
                                .fonts_mut(|f| f.has_glyph(&egui::FontId::proportional(36.), c))
                        {
                            missing.insert(c);
                        }
                    }
                });
            }
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}
