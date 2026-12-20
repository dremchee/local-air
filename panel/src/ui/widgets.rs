//! Shared labels, rows and switches for the touch interface.
use super::*;
use crate::{
    locale::{Key, Locale},
    screen::NEVER,
    settings::{self, MUTED, SURFACE},
};
const WHITE: Color32 = Color32::WHITE;
const FADE_HEIGHT: usize = 156;

fn fade_color(y: usize, height: usize) -> Color32 {
    let t = y as f32 / (height - 1) as f32;
    let t = t * t;
    let opacity = 1. - t * t * (3. - 2. * t);
    Color32::from_rgba_unmultiplied(
        BACKGROUND.r(),
        BACKGROUND.g(),
        BACKGROUND.b(),
        (255. * opacity).round() as u8,
    )
}

// The cached lists contain mostly solid tiles. Blend their two common
// colors once per scanline, leaving only glyphs and corners to interpolate.
pub(super) fn fade_rows(frame: &mut [Pixel], top: usize, scroll: usize) {
    if scroll == 0 {
        return;
    }
    let start = top - nav::MENU_TOP as usize;
    let height = (nav::MENU_TOP as usize + scroll).min(FADE_HEIGHT);
    let bg = crate::ui::PANEL_BACKGROUND;
    let tile = [SURFACE.b(), SURFACE.g(), SURFACE.r(), 255];
    let lines = frame.as_chunks_mut::<SIDE>().0;
    for (y, line) in lines[start..start + height].iter_mut().enumerate() {
        let c = fade_color(y, height);
        let blend = |p: Pixel| {
            let channel = |s: u8, d: u8| {
                s.saturating_add(((u32::from(d) * u32::from(255 - c.a()) + 127) / 255) as u8)
            };
            [
                channel(c.b(), p[0]),
                channel(c.g(), p[1]),
                channel(c.r(), p[2]),
                255,
            ]
        };
        let shaded = blend(tile);
        let background = blend(bg);
        for pixel in line {
            *pixel = if *pixel == tile {
                shaded
            } else if *pixel == bg {
                background
            } else {
                blend(*pixel)
            };
        }
    }
}

/// Text actions share their hit rectangle with the painter. Lists and
/// keyboard keys keep their own selection and press feedback.
#[derive(Clone, Copy)]
pub(super) enum Button {
    Primary,
    Secondary,
    Destructive,
}

impl Button {
    pub(super) fn paint(self, p: &Painter, rect: Rect, text: &str, enabled: bool) {
        let fill = match (self, enabled) {
            (Self::Primary, true) => ACCENT,
            (Self::Destructive, true) => color::DANGER,
            _ => SURFACE,
        };
        p.rect_filled(rect, settings::RADIUS, fill);
        let inset = (rect.width() * 0.06).min(settings::INSET);
        fit_label(
            p,
            rect.center().x,
            rect.center().y,
            Align2::CENTER_CENTER,
            text,
            match (self, enabled) {
                (_, false) => MUTED,
                (Self::Primary, true) => BACKGROUND,
                (Self::Destructive, true) => color::ON_DANGER,
                _ => WHITE,
            },
            rect.width() - inset * 2.,
        );
    }
}

/// Text and numeric keyboards share one surface, including Backspace.
impl Egui {
    pub(super) fn keycap(&self, p: &Painter, rect: Rect, pressed: bool, selected: bool) {
        let idle = if selected { ACCENT } else { SURFACE };
        let amount = if pressed {
            1.
        } else {
            self.nav.motion.key_flash(rect)
        };
        p.rect_filled(
            rect,
            6.,
            idle.lerp_to_gamma(
                if selected {
                    color::KEY_FLASH_SELECTED
                } else {
                    color::KEY_FLASH
                },
                amount,
            ),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn rect(p: &Painter, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color32) {
    p.rect_filled(Rect::from_min_size(pos2(x, y), vec2(w, h)), r, c);
}
pub(super) fn label(p: &Painter, x: f32, y: f32, align: Align2, text: &str, c: Color32) {
    p.text(
        pos2(x, y - 1.),
        align,
        text,
        FontId::proportional(text::LABEL),
        c,
    );
}
pub(super) fn fit_font(p: &Painter, text: &str, size: f32, max_width: f32) -> FontId {
    let width = p
        .layout_no_wrap(text.to_owned(), FontId::proportional(size), WHITE)
        .size()
        .x;
    FontId::proportional(if width > max_width {
        (size * max_width / width).floor()
    } else {
        size
    })
}
pub(super) fn fit_label(
    p: &Painter,
    x: f32,
    y: f32,
    align: Align2,
    text: &str,
    c: Color32,
    width: f32,
) {
    p.text(
        pos2(x, y - 1.),
        align,
        text,
        fit_font(p, text, 30., width),
        c,
    );
}
pub(super) fn interval(locale: Locale, m: u32) -> String {
    match m {
        NEVER => locale.text(Key::Never).into(),
        1 => locale.text(Key::OneMinute).into(),
        _ => locale.text(Key::Minutes).replace("{n}", &m.to_string()),
    }
}
/// The same track geometry for transient page indicators and persistent
/// selectors. A minimum thumb length keeps long city lists legible.
fn scroll_thumb(p: &Painter, track: Rect, offset: f32, limit: f32, color: Color32) {
    if limit <= 0. {
        return;
    }
    let h = track.height();
    let height = (h * h / (h + limit)).max(32.).min(h);
    let y = track.top() + (h - height) * (offset / limit).clamp(0., 1.);
    let rect = Rect::from_min_size(pos2(track.left(), y), vec2(track.width(), height));
    p.rect_filled(rect, track.width() / 2., color);
}

pub(super) fn list_scrollbar(p: &Painter, bounds: Rect, offset: f32, limit: f32) {
    let track = Rect::from_min_size(pos2(701., bounds.top()), vec2(5., bounds.height()));
    scroll_thumb(p, track, offset, limit, color::SCROLL_THUMB);
}

impl Egui {
    pub(super) fn guide_header(&self, p: &Painter, title: &str, step: usize) {
        let x = if step == 1 { settings::LEFT } else { 120. };
        let y = settings::TOP / 2.;
        if step != 1 {
            self.back(p, 30., false);
        }
        p.text(
            pos2(x, y),
            Align2::LEFT_CENTER,
            title,
            fit_font(p, title, 40., 585. - x),
            WHITE,
        );
        for i in 1..=3 {
            let color = if step == i {
                WHITE
            } else {
                color::STEP_INACTIVE
            };
            p.circle_filled(pos2(612. + (i - 1) as f32 * 32., y), 7., color);
        }
    }

    pub(super) fn page_header(&self, p: &Painter, title: &str) {
        self.image(p, "back", settings::LEFT, settings::LEFT);
        fit_label(
            p,
            130.,
            settings::TOP / 2.,
            Align2::LEFT_CENTER,
            title,
            WHITE,
            560.,
        );
    }

    pub(super) fn fixed_header(&self) -> Painter {
        self.ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("fixed header"),
        ))
    }

    /// Keep hit testing below the header, but let the list paint underneath.
    pub(super) fn scrolling_body(&self, p: &Painter, mut bounds: Rect) -> Painter {
        bounds.min.y -= nav::MENU_TOP;
        p.with_clip_rect(bounds)
    }

    /// The first row is fully visible at rest. Extend the gradient into the
    /// scrolling area as content moves under the title.
    pub(super) fn fade_under_header(&self, p: &Painter, top: f32, scroll: f32) {
        Self::fade_edge(p, top, scroll, false);
    }

    pub(super) fn fade_above_footer(&self, p: &Painter, bottom: f32, remaining: f32) {
        Self::fade_edge(p, bottom, remaining, true);
    }

    fn fade_edge(p: &Painter, edge: f32, scroll: f32, reverse: bool) {
        if scroll <= 0. {
            return;
        }
        // Mirror the full gradient under the fixed controls. Only the part
        // extending into the visible list shrinks near the end of the scroll.
        let height = (nav::MENU_TOP + scroll.round()).min(FADE_HEIGHT as f32) as usize;
        let top = if reverse {
            edge + nav::MENU_TOP - height as f32
        } else {
            edge - nav::MENU_TOP
        };
        // A stretched 1 px texture forces a bilinear sample for every pixel
        // on the CGS1. Each horizontal scanline has a single opacity.
        let mut mesh = egui::Mesh::default();
        mesh.reserve_vertices(4 * height);
        mesh.reserve_triangles(2 * height);
        for y in 0..height {
            mesh.add_colored_rect(
                Rect::from_min_size(pos2(0., top + y as f32), vec2(SIDE as f32, 1.)),
                fade_color(if reverse { height - 1 - y } else { y }, height),
            );
        }
        p.add(mesh);
    }

    pub(super) fn scroll_indicator(&self, p: &Painter, end: f32) {
        let opacity = self.nav.motion.bar_opacity();
        if opacity > 0. {
            let track = Rect::from_min_max(pos2(711., nav::MENU_TOP), pos2(718., end));
            scroll_thumb(
                p,
                track,
                self.nav.scroll.round(),
                self.nav.vertical_limit(),
                Color32::from_white_alpha((90. * opacity) as u8),
            );
        }
    }

    pub(super) fn loading_indicator(&self, p: &Painter) {
        self.spinner(p, pos2(360., 360.), "loading", 80., 2000);
    }

    pub(super) fn connecting_indicator(&self, p: &Painter, center: Pos2) {
        self.spinner(p, center, "state_connecting", 44., 1000);
    }

    pub(super) fn spinner(&self, p: &Painter, center: Pos2, name: &str, size: f32, period: u128) {
        let mut mesh = egui::Mesh::with_texture(self.icons[name].id());
        mesh.add_rect_with_uv(
            Rect::from_center_size(center, vec2(size, size)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            WHITE,
        );
        let angle = (self.nav.motion.now.as_millis() % period) as f32 * std::f32::consts::TAU
            / period as f32;
        mesh.rotate(egui::emath::Rot2::from_angle(angle), center);
        p.add(mesh);
    }

    pub(super) fn backspace_icon(&self, p: &Painter, rect: Rect) {
        let top = rect.center() - vec2(16., 12.);
        self.image(p, "key_delete", top.x.round(), top.y.round());
    }

    pub(super) fn toggle(&self, p: &Painter, x: f32, y: f32, enabled: bool) {
        rect(
            p,
            x,
            y - layout::SWITCH_HEIGHT / 2.,
            layout::SWITCH_WIDTH,
            layout::SWITCH_HEIGHT,
            layout::SWITCH_HEIGHT / 2.,
            if enabled { ACCENT } else { color::SWITCH_OFF },
        );
        p.circle_filled(
            pos2(
                x + layout::SWITCH_HEIGHT / 2.
                    + (layout::SWITCH_WIDTH - layout::SWITCH_HEIGHT)
                        * self.nav.motion.switch(y, enabled),
                y,
            ),
            layout::SWITCH_KNOB,
            if enabled { BACKGROUND } else { WHITE },
        );
    }

    pub(super) fn switch_row(
        &self,
        p: &Painter,
        index: usize,
        name: &str,
        on: bool,
        available: bool,
    ) {
        // QBlankItem has the same metrics as QOptionItem, with no background.
        let row = settings::row(index);
        let y = row.center().y;
        let x = row.right() - settings::INSET - layout::SWITCH_WIDTH;
        let left = row.left() + settings::INSET;
        fit_label(
            p,
            left,
            y,
            Align2::LEFT_CENTER,
            name,
            WHITE,
            x - left - settings::GAP,
        );
        let mut layer = p.clone();
        if !available {
            layer.multiply_opacity(0.35);
        }
        self.toggle(&layer, x, y, on);
    }

    pub(super) fn plain_row(&self, p: &Painter, index: usize, name: &str, detail: &str) {
        let row = settings::row(index);
        let y = row.center().y;
        let width = p
            .layout_no_wrap(detail.into(), FontId::proportional(text::LABEL), MUTED)
            .size()
            .x
            .min(300.);
        fit_label(
            p,
            row.left() + settings::INSET,
            y,
            Align2::LEFT_CENTER,
            name,
            WHITE,
            row.width() - 2. * settings::INSET - width - settings::GAP,
        );
        fit_label(
            p,
            row.right() - settings::INSET,
            y,
            Align2::RIGHT_CENTER,
            detail,
            MUTED,
            300.,
        );
    }

    pub(super) fn option(
        &self,
        p: &Painter,
        y: f32,
        name: &str,
        detail: &str,
        checked: Option<bool>,
    ) {
        p.rect_filled(settings::at(y), settings::RADIUS, SURFACE);
        let detail_width = if detail.is_empty() {
            0.
        } else {
            p.layout_no_wrap(detail.to_owned(), FontId::proportional(text::LABEL), MUTED)
                .size()
                .x
                .min(340.)
        };
        fit_label(
            p,
            60.,
            y + 40.,
            Align2::LEFT_CENTER,
            name,
            WHITE,
            535. - detail_width,
        );
        if !detail.is_empty() {
            fit_label(p, 615., y + 40., Align2::RIGHT_CENTER, detail, MUTED, 340.);
        }
        if checked == Some(true) {
            self.image(p, "checked", 628., y + 29.);
        } else if checked.is_none() || !detail.is_empty() {
            self.image(p, "enter", 645., y + 27.);
        }
    }
}

#[test]
fn text_actions_are_centered_and_keep_their_enabled_style() {
    use crate::{location, reset, SIDE};
    let mut ui = Egui::new().unwrap();
    ui.nav.screen.prefs.locale = Locale::Ru;
    ui.nav.screen.prefs.location = location::Selection::from_key("Europe/Moscow");
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut check = |ui: &mut Egui, rect: Rect, fill: Color32, enabled: bool| {
        ui.render(&mut pixels).unwrap();
        let at = |x, y| {
            let [b, g, r, _] = pixels[y * SIDE + x];
            Color32::from_rgb(r, g, b)
        };
        let left = rect.left() as usize + 12;
        let right = rect.right() as usize - 12;
        let center = rect.center().y as usize;
        assert_eq!(at(left, center), fill);
        assert_eq!(at(right, center), fill);
        // Measure the rendered label independently of the rounded corners.
        let mut ink = (left..right).filter(|&x| {
            (center - 21..center + 21)
                .any(|y| at(x, y).r().abs_diff(fill.r()) > if enabled { 160 } else { 75 })
        });
        let first = ink.next().unwrap();
        let last = ink.next_back().unwrap();
        assert!(((first + last) as f32 / 2. - rect.center().x).abs() <= 4.);
        if !enabled {
            assert!((left..right).all(|x| at(x, center).r() <= MUTED.r()));
        }
    };
    ui.nav.begin_guide();
    check(&mut ui, settings::row(5), ACCENT, true);
    ui.nav.open_wifi();
    check(&mut ui, settings::FOOTER, SURFACE, true);
    ui.nav
        .wifi_reply(crate::wifi::Event::Error(crate::wifi::Failure::Timeout));
    ui.nav.tick_ui(std::time::Duration::from_secs(1));
    assert!(matches!(
        ui.nav.wifi.take_request(),
        Some(crate::wifi::Command::Scan)
    ));
    ui.nav
        .wifi_reply(crate::wifi::Event::Error(crate::wifi::Failure::Timeout));
    check(&mut ui, settings::FOOTER, ACCENT, true);
    check(&mut ui, settings::row(4), SURFACE, true);
    ui.nav.open_wifi();
    ui.nav
        .wifi_reply(crate::wifi::Event::Networks(vec![crate::wifi::Network {
            ssid: "Home".into(),
            connected: true,
            ..Default::default()
        }]));
    check(&mut ui, settings::FOOTER, ACCENT, true);
    ui.nav.page = Page::Wifi(crate::wifi::View::Security);
    check(&mut ui, settings::FOOTER, ACCENT, true);
    ui.nav.wifi.selected.security = crate::wifi::Security::Open;
    check(&mut ui, settings::FOOTER, ACCENT, true);
    ui.nav.finish_guide();
    ui.nav.page = Page::Location(location::View::Main);
    check(&mut ui, settings::row(2), SURFACE, true);
    ui.nav.page = Page::Reset(reset::View::Main);
    let (cancel, proceed) = settings::dialog_buttons();
    check(&mut ui, cancel, SURFACE, true);
    check(&mut ui, proceed, ACCENT, true);
    ui.nav.page = Page::Update;
    check(&mut ui, settings::row(5), SURFACE, false);
    #[cfg(not(target_arch = "arm"))]
    {
        ui.nav.update = crate::update::Checker::preview(std::path::Path::new("missing-bundle"));
        use crate::web::Phase;
        for phase in [Phase::Idle, Phase::Current] {
            ui.nav.firmware.phase = phase;
            check(&mut ui, settings::row(5), SURFACE, true);
        }
        ui.nav.firmware.phase = Phase::Ready;
        check(&mut ui, settings::row(5), ACCENT, true);
    }
}

#[test]
fn keyboard_faces_share_the_settings_tile_color() {
    use crate::{
        mqtt_settings::{Field, View},
        offset, wifi, SIDE,
    };
    let mut ui = Egui::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut check = |ui: &mut Egui, keys: &[Rect]| {
        ui.render(&mut pixels).unwrap();
        for r in keys {
            let x = r.left() as usize + 9;
            let y = r.top() as usize + 9;
            let [b, g, r, _] = pixels[y * SIDE + x];
            assert_eq!(
                Color32::from_rgb(r, g, b),
                SURFACE,
                "{:?} at {x},{y}",
                ui.nav.page
            );
        }
    };
    for view in [wifi::View::Name, wifi::View::Password] {
        ui.nav.page = Page::Wifi(view);
        let mut keys = Vec::new();
        ui.nav.wifi.keyboard.layout(|_, rect| keys.push(rect));
        check(&mut ui, &keys);
    }
    for (field, pad) in [
        (Field::Host, Some(true)),
        (Field::Port, Some(false)),
        (Field::Password, None),
    ] {
        ui.nav.page = Page::Broker(View::Input(field));
        ui.nav.broker.keyboard.number_pad = pad;
        let mut keys = Vec::new();
        ui.nav.broker.keyboard.layout(|_, rect| keys.push(rect));
        check(&mut ui, &keys);
    }
    ui.nav.page = Page::Offset(offset::View::Keyboard);
    let keys = (0..offset::KEYS.len())
        .map(offset::key_rect)
        .collect::<Vec<_>>();
    check(&mut ui, &keys);
}

#[test]
fn keyboard_feedback_follows_the_original_key_and_clears_on_cancel() {
    use crate::{
        location,
        mqtt_settings::{Field, View},
        offset,
        touch::Pointer,
        wifi, SIDE,
    };
    let mut ui = Egui::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    // Hold near the right edge, enter the gap, then return without dragging.
    for (page, pad, edge, y) in [
        (
            Page::Broker(View::Input(Field::Port)),
            Some(false),
            244.,
            314.,
        ),
        (
            Page::Broker(View::Input(Field::Host)),
            Some(true),
            244.,
            314.,
        ),
        (Page::Broker(View::Input(Field::Username)), None, 76., 314.),
        (Page::Broker(View::Input(Field::Password)), None, 76., 314.),
        (Page::Offset(offset::View::Keyboard), None, 245., 385.),
        (Page::Wifi(wifi::View::Name), None, 76., 314.),
        (Page::Location(location::View::Search), None, 76., 314.),
    ] {
        ui.nav.page = page;
        ui.nav.broker.keyboard.number_pad = pad;
        let inside = pos2(edge - 2., y);
        let gap = pos2(edge + 3., y);
        ui.render(&mut frame).unwrap();
        let idle = frame.clone();
        assert!(ui.nav.input(Pointer::Down(inside)), "{page:?}");
        ui.render(&mut frame).unwrap();
        let pressed = frame.clone();
        let sample = (y as usize - 30) * SIDE + edge as usize - 10;
        assert_ne!(pressed[sample], idle[sample], "{page:?}");
        if pad.is_some() || page == Page::Broker(View::Input(Field::Password)) {
            // No magnified character over the input field for a PIN pad or masked password.
            assert!(pressed[..274 * SIDE] == idle[..274 * SIDE], "{page:?}");
        }
        for (event, expected) in [
            (Pointer::Move(gap), &idle),
            (Pointer::Move(inside), &pressed),
            (Pointer::Cancel, &idle),
        ] {
            assert!(ui.nav.input(event), "{page:?}");
            ui.render(&mut frame).unwrap();
            assert!(frame == *expected, "{page:?} {event:?}");
        }
        ui.nav.input(Pointer::Up(inside));
        ui.render(&mut frame).unwrap();
        assert!(frame == idle, "{page:?}");
        // Lifting in the gap or returning after a drag must not type.
        for (movement, up) in [(gap, gap), (inside + vec2(25., 0.), inside)] {
            ui.nav.input(Pointer::Down(inside));
            ui.nav.input(Pointer::Move(movement));
            ui.nav.input(Pointer::Up(up));
            ui.render(&mut frame).unwrap();
            assert!(frame == idle, "{page:?}");
        }
        ui.nav.input(Pointer::Down(inside));
        ui.nav.input(Pointer::Move(gap));
        ui.nav.input(Pointer::Move(inside));
        assert!(ui.nav.input(Pointer::Up(inside)));
        ui.render(&mut frame).unwrap();
        assert_eq!(frame[sample], idle[sample], "{page:?}");
        assert!(frame[..274 * SIDE] != idle[..274 * SIDE], "{page:?}");
        // Restore the shared broker editor before testing the next field.
        ui.nav.broker.keyboard = Default::default();
    }
}

#[test]
fn quick_key_taps_leave_a_highlight_until_the_last_animation_frame() {
    use crate::{
        location,
        mqtt_settings::{Field, View},
        offset,
        touch::Pointer,
        wifi, SIDE,
    };
    use std::time::Duration;
    let ms = Duration::from_millis;
    for (page, x, y) in [
        (Page::Wifi(wifi::View::Password), 45, 314),
        (Page::Broker(View::Input(Field::Password)), 45, 314),
        (Page::Location(location::View::Search), 45, 314),
        (Page::Offset(offset::View::Keyboard), 130, 385),
    ] {
        let mut ui = Egui::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.nav.page = page;
        let sample = (y - 28) * SIDE + x;
        let point = pos2(x as f32, y as f32);
        ui.nav.input_at(Pointer::Down(point), ms(10));
        ui.nav.input_at(Pointer::Up(point), ms(18));
        let mut brightness = |time| {
            ui.nav.tick_ui(ms(time));
            ui.render(&mut pixels).unwrap();
            pixels[sample][0]
        };
        let peak = brightness(22);
        let fading = brightness(90);
        assert!(peak > fading && fading > SURFACE.b(), "{page:?}");
        assert_eq!(brightness(220), SURFACE.b());
        assert!(!ui.nav.motion.animating());
    }
}

#[test]
fn power_off_drops_a_held_key_and_hides_passwords_before_wake() {
    use crate::{
        mqtt_settings::{Field, View},
        screen::Mode,
        touch::Pointer,
        wifi,
    };
    use std::time::Duration;
    for page in [
        Page::Wifi(wifi::View::Password),
        Page::Broker(View::Input(Field::Password)),
    ] {
        let mut n = Navigation::co2();
        n.page = page;
        let point = pos2(45., 314.);
        let eye = pos2(615., 170.);
        n.input(Pointer::Down(eye));
        n.input(Pointer::Up(eye));
        assert!(n.wifi.keyboard.reveal || n.broker.keyboard.reveal);
        n.input(Pointer::Down(point));
        n.power_key(true, Duration::from_secs(1));
        n.power_key(false, Duration::from_millis(1100));
        assert_eq!(n.screen.mode, Mode::Off);
        assert!(!n.touching(), "{page:?}");
        assert!(!n.wifi.keyboard.reveal && !n.broker.keyboard.reveal);
        n.input(Pointer::Down(point));
        n.input(Pointer::Up(point));
        assert_eq!(n.screen.mode, Mode::Active);
        assert!(n.wifi.keyboard.text().is_empty() && n.broker.keyboard.text().is_empty());
        assert!(n.wifi.take_request().is_none());
    }
}
