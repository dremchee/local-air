use crate::nav::MENU_TOP;
use crate::ui::{
    widgets::{fit_label, Button},
    *,
};

const WHITE: Color32 = Color32::WHITE;
const INK: Color32 = Color32::from_rgb(16, 16, 42);
const HEIGHT: f32 = 570.;

fn paragraph(p: &Painter, y: f32, text: &str) -> f32 {
    let g = p.layout(text.into(), FontId::proportional(28.), WHITE, 600.);
    let height = g.size().y;
    p.galley(pos2(60., y), g, WHITE);
    y + height.ceil() + 20.
}

fn table(p: &Painter, mut y: f32, rows: &[(&str, &str)]) -> f32 {
    let line = |y| {
        p.rect_filled(
            Rect::from_min_size(pos2(60., y), vec2(600., 2.)),
            1.,
            Color32::from_white_alpha(51),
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
            Color32::from_white_alpha(140),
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
        if self.nav.page != Page::TvocHelp {
            return false;
        }
        let locale = self.nav.screen.prefs.locale;
        let t = |key| locale.text(key);
        let clip = Rect::from_min_size(pos2(0., MENU_TOP), vec2(720., SIDE as f32 - MENU_TOP));
        let body = &self.scrolling_body(p, clip);
        let top = MENU_TOP - self.nav.scroll.round();
        let mut y = paragraph(body, top, t(Key::TvocIntro));
        let full = format!("240 {}", t(Key::MinuteShort));
        y = table(
            body,
            y,
            &[
                (t(Key::TvocStart), t(Key::TvocDuration)),
                (t(Key::TvocFirst), &full),
                (t(Key::TvocAfterReset), &full),
                (t(Key::TvocNoBaseline), &full),
            ],
        );
        y = paragraph(body, y + 20., t(Key::TvocMinimum));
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
        let height = y - top;
        self.nav.tvoc.max_scroll.set((height - HEIGHT).max(0.));
        self.fade_under_header(body, clip.top(), self.nav.scroll);
        self.image(p, "back", 30., 30.);
        fit_label(
            p,
            130.,
            60.,
            Align2::LEFT_CENTER,
            t(Key::TvocHelp),
            WHITE,
            560.,
        );
        let alpha = self.nav.motion.bar_opacity();
        if height > HEIGHT && alpha > 0. {
            let ratio = HEIGHT / height;
            body.rect_filled(
                Rect::from_min_size(
                    pos2(712., MENU_TOP + self.nav.scroll * ratio),
                    vec2(8., HEIGHT * ratio),
                ),
                4.,
                Color32::from_white_alpha((76. * alpha) as u8),
            );
        }
        true
    }

    pub(in crate::ui) fn tvoc_warning(&self, p: &Painter) {
        if !self.nav.tvoc_modal() {
            return;
        }
        let locale = self.nav.screen.prefs.locale;
        p.rect_filled(
            Rect::from_min_size(pos2(66., 77.), vec2(588., 600.)),
            24.,
            Color32::from_white_alpha(242),
        );
        let mut job = egui::text::LayoutJob::simple(
            locale.text(Key::TvocPower).into(),
            FontId::proportional(30.),
            INK,
            480.,
        );
        job.halign = egui::Align::Center;
        let g = p.layout_job(job);
        #[cfg(test)]
        assert!(g.size().y < 380.);
        p.galley(pos2(360., 165.), g, INK);
        let r = super::ok();
        let mut button = p.clone();
        if self.nav.tvoc.pressed {
            button.multiply_opacity(0.5);
        }
        Button::Primary.paint(&button, r, locale.text(Key::Ok), true);
    }
}
