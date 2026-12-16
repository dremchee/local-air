//! Read-only progress on the TVOC settings page. The station owns the timer.
use crate::{
    app::measurements::countdown,
    locale::{Key, Locale},
    ui::widgets,
};
use egui::{pos2, Align2, Color32, FontId, Painter};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) struct Startup {
    total_ms: u64,
    remaining_seconds: u64,
    cold: bool,
}

impl Startup {
    pub(in crate::ui) fn read(state: &Value) -> Option<Self> {
        if state["simulated"] == true && state["scenario"] == "reset" {
            return None;
        }
        let sample = &state["sensors"]["tvoc"];
        let cold = match sample["status"].as_str()? {
            "initializing" => true,
            "preparing" => false,
            _ => return None,
        };
        let left = sample["remaining_ms"].as_u64()?;
        let total_ms = match sample.get("startup_ms") {
            Some(ms) => ms.as_u64()?,
            // Older stations had fixed durations. Do not treat the initial
            // zero-poll snapshot or a generic "preparing" as a completed timer.
            None if left == 0 && (!cold || sample["polls"].as_u64().unwrap_or(0) == 0) => {
                return None
            }
            None if cold => 14_400_000,
            None => 720_000,
        };
        if !(1..=14_400_000).contains(&total_ms) || left > total_ms {
            return None;
        }
        Some(Self {
            cold,
            total_ms,
            remaining_seconds: left.div_ceil(1000),
        })
    }

    fn note(self) -> Key {
        match (self.cold, self.remaining_seconds) {
            (true, 0) => Key::TvocWaiting,
            (true, _) => Key::TvocStarting,
            (false, _) => Key::TvocPreparing,
        }
    }

    fn progress(self) -> f32 {
        self.total_ms.saturating_sub(self.remaining_seconds * 1000) as f32 / self.total_ms as f32
    }

    pub(in crate::ui) fn paint(self, p: &Painter, locale: Locale) {
        paint_progress(
            p,
            locale,
            locale.text(self.note()),
            self.remaining_seconds,
            self.progress(),
        );
    }
}

pub(in crate::ui) fn paint_progress(
    p: &Painter,
    locale: Locale,
    note: &str,
    seconds: u64,
    fraction: f32,
) {
    let white = Color32::WHITE;
    let note = p.layout(note.into(), FontId::proportional(30.), white, 660.);
    p.galley(pos2(30., 120.), note, white);

    // Modules/ResetSensors/TVOC.qml reserves the bottom 150 px for
    // the timer, 7 px progress bar and a two-line navigation hint.
    widgets::label(
        p,
        360.,
        565.,
        Align2::CENTER_CENTER,
        &countdown(seconds * 1000),
        Color32::from_white_alpha(128),
    );
    widgets::rect(p, 30., 600., 660., 7., 3.5, Color32::from_white_alpha(128));
    let width = (660. * fraction).round();
    if width >= 1. {
        widgets::rect(p, 30., 600., width, 7., 3.5, white);
    }
    let text = locale.text(Key::TvocCanLeave);
    let mut size = 30.;
    let hint = loop {
        let job = egui::text::LayoutJob {
            halign: egui::Align::Center,
            ..egui::text::LayoutJob::simple(text.into(), FontId::proportional(size), white, 600.)
        };
        let g = p.layout_job(job);
        if g.size().y <= 70. || size <= 22. {
            break g;
        }
        size -= 1.;
    };
    let y = 662. - hint.size().y / 2.;
    p.galley(pos2(360., y.round()), hint, white);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{nav::Page, offset::View, screen::Mode, touch::Pointer, Egui, SIDE};
    use serde_json::json;

    fn frame(status: &str, left: u64, total: u64) -> Value {
        json!({"version":1,"simulated":false,"now_ms":0,"clock_available":false,
          "sensors":{"tvoc":{"status":status,"remaining_ms":left,"startup_ms":total,
            "value":null,"polls":2},"co2":{"status":"collecting","value":750}}})
    }

    #[test]
    fn total_comes_from_the_sensor_and_expired_does_not_mean_ready() {
        for (status, total, key) in [
            ("preparing", 90_000, Key::TvocPreparing),
            ("preparing", 720_000, Key::TvocPreparing),
            ("initializing", 14_400_000, Key::TvocStarting),
        ] {
            let at = |left| Startup::read(&frame(status, left, total)).unwrap();
            assert_eq!(at(total).progress(), 0.);
            assert_eq!(at(total / 2).progress(), 0.5);
            assert_eq!(at(total / 2).note(), key);
            assert_eq!(at(1).remaining_seconds, 1);
            assert_eq!(at(0).progress(), 1.);
            assert_eq!(
                at(0).note(),
                if status == "initializing" {
                    Key::TvocWaiting
                } else {
                    key
                }
            );
        }
        let mut old = frame("initializing", 0, 0);
        old["sensors"]["tvoc"]
            .as_object_mut()
            .unwrap()
            .remove("startup_ms");
        assert_eq!(Startup::read(&old).unwrap().note(), Key::TvocWaiting);
        old["sensors"]["tvoc"]["polls"] = json!(0);
        assert!(Startup::read(&old).is_none());
        old["sensors"]["tvoc"]["status"] = json!("preparing");
        assert!(Startup::read(&old).is_none());
        old["sensors"]["tvoc"]["remaining_ms"] = json!(360000);
        assert_eq!(Startup::read(&old).unwrap().progress(), 0.5);
        for bad in [
            frame("preparing", 1, 0),
            frame("preparing", 100, 99),
            frame("initializing", u64::MAX, u64::MAX),
            frame("initializing", 1, 14_400_001),
            frame("collecting", 100, 200),
            frame("stale", 100, 200),
            frame("abnormal", 0, 200),
        ] {
            assert!(Startup::read(&bad).is_none());
        }
        for bad in [Value::Null, json!(-1), json!("100")] {
            let mut s = frame("initializing", 10, 20);
            s["sensors"]["tvoc"]["remaining_ms"] = bad;
            assert!(Startup::read(&s).is_none());
        }
        let mut sim = frame("initializing", 10, 20);
        sim["simulated"] = json!(true);
        sim["scenario"] = json!("reset");
        assert!(Startup::read(&sim).is_none());
    }

    #[test]
    fn only_a_visible_timer_requests_a_frame_between_polls() {
        let mut ui = Egui::new().unwrap();
        ui.update(&frame("initializing", 1001, 14_400_000)).unwrap();
        let next = frame("initializing", 1000, 14_400_000);
        assert!(ui.countdown_changed(&next)); // Compact tVOC alongside the main CO₂ card.
        ui.nav.page = Page::Quick;
        assert!(!ui.countdown_changed(&next));
        ui.nav.page = Page::Offset(View::ResetTvoc);
        assert!(ui.countdown_changed(&next));
        ui.update(&next).unwrap();
        assert!(!ui.countdown_changed(&frame("initializing", 1, 14_400_000)));
        let last = frame("initializing", 0, 14_400_000);
        assert!(ui.countdown_changed(&last));
        for mode in [Mode::Saver, Mode::Off] {
            ui.nav.screen.mode = mode;
            assert!(!ui.countdown_changed(&last));
        }
        ui.nav.screen.mode = Mode::Active;
        ui.nav.page = Page::Offset(View::ResetCo2);
        assert!(!ui.countdown_changed(&last));
    }

    #[test]
    fn warmup_and_pending_baseline_render_on_the_active_page_without_enabling_reset() {
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::Offset(View::ResetTvoc);
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        for locale in Locale::ALL {
            ui.nav.screen.prefs.locale = locale;
            for (status, left, total) in [
                ("preparing", 360_000, 720_000),
                ("initializing", 7_200_000, 14_400_000),
                ("initializing", 0, 14_400_000),
            ] {
                ui.update(&frame(status, left, total)).unwrap();
                ui.render(&mut pixels).unwrap();
                assert_eq!(pixels[SIDE * 603 + 100], [255; 4]);
                assert_eq!(pixels[SIDE * 603 + 620] == [255; 4], left == 0);
                assert!(pixels[SIDE * 627..SIDE * 701]
                    .iter()
                    .any(|pixel| pixel[1] > 180));
                assert_eq!(ui.values[1].value, None);
                assert_eq!(ui.values[2].value, Some(750.));
            }
        }
        let before = ui.nav.screen.prefs;
        for down in [true, false] {
            ui.nav.input(Pointer::button(360., 660., down));
        }
        assert_eq!(ui.nav.screen.prefs, before);
        assert!(!ui.nav.reset_pending);
        assert_eq!(ui.nav.page, Page::Offset(View::ResetTvoc));
        let mut ready = frame("collecting", 0, 720_000);
        ready["sensors"]["tvoc"]["value"] = json!(231.);
        ui.update(&ready).unwrap();
        ui.render(&mut pixels).unwrap();
        assert!(ui.tvoc_startup.is_none());
        assert_ne!(pixels[SIDE * 603 + 100], [255; 4]);
        assert_eq!(ui.values[1].value, Some(231.));
    }
}
