use crate::nav::MENU_TOP;
use crate::ui::{
    widgets::{fit_label, Button},
    *,
};

const WHITE: Color32 = Color32::WHITE;
const HEIGHT: f32 = 570.;

fn paragraph(p: &Painter, y: f32, text: &str) -> f32 {
    typography::BODY
        .layout(p, text, 600., WHITE)
        .paint(p, pos2(60., y))
        + typography::GAP
}

fn table(p: &Painter, mut y: f32, rows: &[(&str, &str)]) -> f32 {
    let line = |y| {
        p.rect_filled(
            Rect::from_min_size(pos2(60., y), vec2(600., 2.)),
            1.,
            color::DIVIDER,
        );
    };
    line(y);
    for &(key, value) in rows {
        fit_label(
            p,
            60.,
            y + 30.,
            Align2::LEFT_CENTER,
            key,
            color::variant::MUTED_TVOC,
            310.,
        );
        fit_label(p, 400., y + 30., Align2::LEFT_CENTER, value, WHITE, 260.);
        y += 60.;
        line(y);
    }
    y + 2.
}

impl Egui {
    pub(in crate::ui) fn tvoc_page(&self, p: &Painter) -> bool {
        if self.app.navigation.page != Page::TvocHelp {
            return false;
        }
        let locale = self.app.screen.prefs.locale;
        let t = |key| locale.text(key);
        let clip = Rect::from_min_size(pos2(0., MENU_TOP), vec2(720., SIDE as f32 - MENU_TOP));
        let body = &self.scrolling_body(p, clip);
        let scroll = self.app.visual_scroll();
        let top = MENU_TOP - scroll;
        let mut y = paragraph(body, top, t(Key::TvocIntro));
        let full = t(Key::Minutes).replace("{n}", "240");
        y = table(
            body,
            y,
            &[
                (t(Key::TvocStart), t(Key::TvocDuration)),
                (t(Key::TvocFirst), &full),
                (t(Key::TvocAfterReset), &full),
            ],
        );
        y = paragraph(body, y + 20., t(Key::TvocRestart));
        let (h, m, s, d) = (
            t(Key::HourShort),
            t(Key::MinuteShort),
            t(Key::SecondShort),
            t(Key::DayShort),
        );
        y = table(
            body,
            y,
            &[
                (t(Key::TvocAge), t(Key::TvocBase)),
                (&format!("≤ 1 {h}"), &format!("30 {s}")),
                (&format!("1–12 {h}"), &format!("90 {s}")),
                (&format!("12–48 {h}"), &format!("6 {m}")),
                (&format!("> 48 {h}, < 7 {d}"), &format!("12 {m}")),
                (&format!("≥ 7 {d}"), &full),
            ],
        );
        y = paragraph(body, y + 20., t(Key::TvocMinimum));
        let height = y - top;
        self.app
            .sensors
            .tvoc
            .max_scroll
            .set((height - HEIGHT).max(0.));
        self.fade_under_header(body, MENU_TOP, scroll);
        self.scroll_indicator(body, MENU_TOP + HEIGHT);
        let header = &self.fixed_header();
        self.page_header(header, t(Key::TvocHelp));
        true
    }

    pub(in crate::ui) fn tvoc_warning(&self, p: &Painter) {
        if !self.app.tvoc_modal() {
            return;
        }
        let locale = self.app.screen.prefs.locale;
        p.rect_filled(p.clip_rect(), 0., crate::ui::BACKGROUND);
        self.dialog_message(
            p,
            Dialog::Power,
            locale.text(Key::Tvoc),
            locale.text(Key::TvocPower),
        );
        let r = super::ok();
        let mut button = p.clone();
        if self.app.sensors.tvoc.pressed {
            button.multiply_opacity(0.5);
        }
        Button::Primary.paint(&button, r, locale.text(Key::Ok), true);
    }
}
