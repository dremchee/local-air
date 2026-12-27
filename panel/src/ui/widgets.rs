//! Shared labels, rows and switches for the touch interface.
use super::*;
#[cfg(test)]
use crate::locale::Locale;
use crate::ui::settings::{self, SURFACE};
use air_ui::widget::{
    list::Marks, Header, Keycap, OptionRow, PlainRow, Scroll, Spinner, Switch, SwitchRow, Trailing,
};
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

pub(super) use air_ui::widget::Button;

/// Text and numeric keyboards share one surface, including Backspace.
impl Egui {
    pub(super) fn keycap(&self, app: &App, p: &Painter, rect: Rect, pressed: bool, selected: bool) {
        let flash = if pressed {
            1.
        } else {
            app.navigation.motion.key_flash(rect.into())
        };
        Keycap { selected, flash }.paint(p, rect);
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
pub(super) use air_ui::label::{fit_font, fit_label};
pub(super) fn list_scrollbar(p: &Painter, bounds: Rect, offset: f32, limit: f32) {
    Scroll { offset, limit }.list_bar(p, bounds);
}

impl Egui {
    pub(super) fn guide_header(&self, p: &Painter, title: &str, step: usize) {
        if step != 1 {
            self.back(p, 30., false);
        }
        air_ui::widget::StepHeader {
            title,
            step,
            steps: 3,
        }
        .paint(p);
    }

    pub(super) fn settings_shortcut_button(&self, app: &App, p: &Painter) -> bool {
        let icon = match app.settings_shortcut() {
            Some(Page::Sensors) => self.icon("home"),
            Some(Page::Menu) => air_ui::icon::Icon {
                size: vec2(32., 36.),
                ..self.icon("quick-settings")
            },
            _ => return false,
        };
        let center: Pos2 = nav::SETTINGS_SHORTCUT.center().into();
        p.circle_filled(center, 30., Color32::from_white_alpha(26));
        icon.paint(p, center - icon.size * 0.5);
        true
    }

    pub(super) fn page_header(&self, app: &App, p: &Painter, title: &str) -> Rect {
        let mut header = Header::new(title, self.icon("back"));
        if self.settings_shortcut_button(app, p) {
            header = header.width(480.);
        }
        header.paint(p)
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

    pub(super) fn scroll_indicator(&self, app: &App, p: &Painter, end: f32) {
        Scroll {
            offset: app.navigation.scroll.round(),
            limit: app.vertical_limit(),
        }
        .page_bar(p, end, app.navigation.motion.bar_opacity());
    }

    pub(super) fn loading_indicator(&self, app: &App, p: &Painter) {
        self.spinner(app, p, pos2(360., 360.), "loading", 80., 2000);
    }

    pub(super) fn connecting_indicator(&self, app: &App, p: &Painter, center: Pos2) {
        self.spinner(app, p, center, "state_connecting", 44., 1000);
    }

    pub(super) fn spinner(
        &self,
        app: &App,
        p: &Painter,
        center: Pos2,
        name: &str,
        size: f32,
        period: u128,
    ) {
        Spinner {
            icon: self.icon(name),
            size,
            angle: Spinner::angle_at(app.navigation.motion.now.as_millis(), period),
        }
        .paint(p, center);
    }

    pub(super) fn backspace_icon(&self, p: &Painter, rect: Rect) {
        let top = rect.center() - vec2(16., 12.);
        self.image(p, "key_delete", top.x.round(), top.y.round());
    }

    pub(super) fn toggle(&self, app: &App, p: &Painter, x: f32, y: f32, enabled: bool) {
        self.switch(app, y, enabled).paint(p, x, y);
    }

    pub(super) fn switch(&self, app: &App, y: f32, on: bool) -> Switch {
        Switch {
            on,
            position: app.navigation.motion.switch(y, on),
        }
    }

    pub(super) fn switch_row(
        &self,
        app: &App,
        p: &Painter,
        index: usize,
        name: &str,
        on: bool,
        available: bool,
    ) {
        // QBlankItem has the same metrics as QOptionItem, with no background.
        let row = settings::row(index);
        SwitchRow {
            name,
            switch: self.switch(app, row.center().y, on),
            available,
        }
        .paint(p, row);
    }

    /// Keep row transitions and their switches on the same animation clock.
    pub(super) fn settings_list<A>(
        &self,
        app: &App,
        p: &Painter,
        list: &air_ui::widget::list::List<'_, A>,
    ) {
        let motion = &app.navigation.motion;
        list.paint_moving(
            p,
            self.marks(),
            |y, on| motion.switch(y, on),
            motion.rows(),
            motion.now,
        );
    }

    /// The icons settings lists draw at the end of rows.
    pub(in crate::ui) fn marks(&self) -> Marks {
        Marks {
            check: self.icon("checked"),
            enter: self.icon("enter"),
        }
    }

    pub(super) fn plain_row(&self, p: &Painter, index: usize, name: &str, detail: &str) {
        PlainRow { name, detail }.paint(p, settings::row(index));
    }

    pub(super) fn option(
        &self,
        p: &Painter,
        y: f32,
        name: &str,
        detail: &str,
        checked: Option<bool>,
    ) {
        let trailing = if checked == Some(true) {
            Trailing::Check(self.icon("checked"))
        } else if checked.is_none() || !detail.is_empty() {
            Trailing::Enter(self.icon("enter"))
        } else {
            Trailing::None
        };
        OptionRow {
            name,
            detail,
            trailing,
        }
        .paint(p, settings::at(y));
    }
}

#[test]
fn text_actions_are_centered_and_keep_their_enabled_style() {
    use crate::{location, reset, SIDE};
    let mut ui = Preview::new().unwrap();
    ui.app.screen.prefs.locale = Locale::Ru;
    ui.app.screen.prefs.location = location::Selection::from_key("Europe/Moscow");
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut check = |ui: &mut Preview, rect: Rect, fill: Color32, enabled: bool| {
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
            assert!((left..right).all(|x| at(x, center).r() <= color::MUTED.r()));
        }
    };
    ui.app.begin_guide();
    check(&mut ui, settings::row(5), ACCENT, true);
    ui.app.open_wifi();
    check(&mut ui, settings::FOOTER, SURFACE, true);
    ui.app
        .wifi_reply(crate::wifi::Event::Error(crate::wifi::Failure::Timeout));
    ui.app.tick_ui(std::time::Duration::from_secs(1));
    assert!(matches!(
        ui.app.connectivity.wifi.take_request(),
        Some(crate::wifi::Command::Scan)
    ));
    ui.app
        .wifi_reply(crate::wifi::Event::Error(crate::wifi::Failure::Timeout));
    check(&mut ui, settings::FOOTER, ACCENT, true);
    check(&mut ui, settings::row(4), SURFACE, true);
    ui.app.open_wifi();
    ui.app
        .wifi_reply(crate::wifi::Event::Networks(vec![crate::wifi::Network {
            ssid: "Home".into(),
            connected: true,
            ..Default::default()
        }]));
    check(&mut ui, settings::FOOTER, ACCENT, true);
    ui.app.navigation.page = Page::Wifi(crate::wifi::View::Security);
    check(&mut ui, settings::FOOTER, ACCENT, true);
    ui.app.connectivity.wifi.selected.security = crate::wifi::Security::Open;
    check(&mut ui, settings::FOOTER, ACCENT, true);
    ui.app.finish_guide();
    ui.app.navigation.page = Page::Location(location::View::Main);
    check(&mut ui, settings::row(2), SURFACE, true);
    ui.app.navigation.page = Page::Reset(reset::View::Main);
    let (cancel, proceed) = crate::settings::dialog_buttons();
    check(&mut ui, cancel.into(), SURFACE, true);
    check(&mut ui, proceed.into(), ACCENT, true);
    ui.app.navigation.page = Page::Update;
    #[cfg(not(target_arch = "arm"))]
    {
        ui.app.maintenance.update =
            crate::update::Checker::preview(std::path::Path::new("missing-bundle"));
        use crate::services::online::lcd::Phase;
        for phase in [Phase::Idle, Phase::Current] {
            ui.app.maintenance.firmware.phase = phase;
            check(&mut ui, settings::row(5), SURFACE, true);
        }
        ui.app.maintenance.firmware.phase = Phase::Ready;
        check(&mut ui, settings::row(5), ACCENT, true);
    }
}

#[test]
fn keyboard_faces_share_the_settings_tile_color() {
    use crate::{
        mqtt_settings::{Field, View},
        offset, wifi, SIDE,
    };
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut check = |ui: &mut Preview, keys: &[Rect]| {
        ui.render(&mut pixels).unwrap();
        for r in keys {
            let x = r.left() as usize + 9;
            let y = r.top() as usize + 9;
            let [b, g, r, _] = pixels[y * SIDE + x];
            assert_eq!(
                Color32::from_rgb(r, g, b),
                SURFACE,
                "{:?} at {x},{y}",
                ui.app.navigation.page
            );
        }
    };
    for view in [wifi::View::Name, wifi::View::Password] {
        ui.app.navigation.page = Page::Wifi(view);
        let mut keys = Vec::new();
        ui.app
            .connectivity
            .wifi
            .keyboard
            .layout(|_, area| keys.push(area.into()));
        check(&mut ui, &keys);
    }
    for (field, pad) in [
        (Field::Host, Some(true)),
        (Field::Port, Some(false)),
        (Field::Password, None),
    ] {
        ui.app.navigation.page = Page::Broker(View::Input(field));
        ui.app.connectivity.mqtt.broker.keyboard.number_pad = pad;
        let mut keys = Vec::new();
        ui.app
            .connectivity
            .mqtt
            .broker
            .keyboard
            .layout(|_, area| keys.push(area.into()));
        check(&mut ui, &keys);
    }
    ui.app.navigation.page = Page::Offset(offset::View::Keyboard);
    let keys = (0..offset::KEYS.len())
        .map(|k| offset::key_area(k).into())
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
    let mut ui = Preview::new().unwrap();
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
        ui.app.navigation.page = page;
        ui.app.connectivity.mqtt.broker.keyboard.number_pad = pad;
        let inside = pos2(edge - 2., y);
        let gap = pos2(edge + 3., y);
        ui.render(&mut frame).unwrap();
        let idle = frame.clone();
        assert!(ui.app.input(Pointer::Down(inside.into())), "{page:?}");
        ui.render(&mut frame).unwrap();
        let pressed = frame.clone();
        let sample = (y as usize - 30) * SIDE + edge as usize - 10;
        assert_ne!(pressed[sample], idle[sample], "{page:?}");
        if pad.is_some() || page == Page::Broker(View::Input(Field::Password)) {
            // No magnified character over the input field for a PIN pad or masked password.
            assert!(pressed[..274 * SIDE] == idle[..274 * SIDE], "{page:?}");
        }
        for (event, expected) in [
            (Pointer::Move(gap.into()), &idle),
            (Pointer::Move(inside.into()), &pressed),
            (Pointer::Cancel, &idle),
        ] {
            assert!(ui.app.input(event), "{page:?}");
            ui.render(&mut frame).unwrap();
            assert!(frame == *expected, "{page:?} {event:?}");
        }
        ui.app.input(Pointer::Up(inside.into()));
        ui.render(&mut frame).unwrap();
        assert!(frame == idle, "{page:?}");
        // Lifting in the gap or returning after a drag must not type.
        for (movement, up) in [(gap, gap), (inside + vec2(25., 0.), inside)] {
            ui.app.input(Pointer::Down(inside.into()));
            ui.app.input(Pointer::Move(movement.into()));
            ui.app.input(Pointer::Up(up.into()));
            ui.render(&mut frame).unwrap();
            assert!(frame == idle, "{page:?}");
        }
        ui.app.input(Pointer::Down(inside.into()));
        ui.app.input(Pointer::Move(gap.into()));
        ui.app.input(Pointer::Move(inside.into()));
        assert!(ui.app.input(Pointer::Up(inside.into())));
        ui.render(&mut frame).unwrap();
        assert_eq!(frame[sample], idle[sample], "{page:?}");
        assert!(frame[..274 * SIDE] != idle[..274 * SIDE], "{page:?}");
        // Restore the shared broker editor before testing the next field.
        ui.app.connectivity.mqtt.broker.keyboard = Default::default();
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
        let mut ui = Preview::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.app.navigation.page = page;
        let sample = (y - 28) * SIDE + x;
        let point = pos2(x as f32, y as f32);
        ui.app.input_at(Pointer::Down(point.into()), ms(10));
        ui.app.input_at(Pointer::Up(point.into()), ms(18));
        let mut brightness = |time| {
            ui.app.tick_ui(ms(time));
            ui.render(&mut pixels).unwrap();
            pixels[sample][0]
        };
        let peak = brightness(22);
        let fading = brightness(90);
        assert!(peak > fading && fading > SURFACE.b(), "{page:?}");
        assert_eq!(brightness(220), SURFACE.b());
        assert!(!ui.app.navigation.motion.animating());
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
        let mut n = App::co2();
        n.navigation.page = page;
        let point = pos2(45., 314.);
        let eye = pos2(615., 170.);
        n.input(Pointer::Down(eye.into()));
        n.input(Pointer::Up(eye.into()));
        assert!(n.connectivity.wifi.keyboard.reveal || n.connectivity.mqtt.broker.keyboard.reveal);
        n.input(Pointer::Down(point.into()));
        n.power_key(true, Duration::from_secs(1));
        n.power_key(false, Duration::from_millis(1100));
        assert_eq!(n.screen.mode, Mode::Off);
        assert!(!n.touching(), "{page:?}");
        assert!(
            !n.connectivity.wifi.keyboard.reveal && !n.connectivity.mqtt.broker.keyboard.reveal
        );
        n.input(Pointer::Down(point.into()));
        n.input(Pointer::Up(point.into()));
        assert_eq!(n.screen.mode, Mode::Active);
        assert!(
            n.connectivity.wifi.keyboard.text().is_empty()
                && n.connectivity.mqtt.broker.keyboard.text().is_empty()
        );
        assert!(n.connectivity.wifi.take_request().is_none());
    }
}
