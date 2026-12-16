//! Only the worker touches loopback HTTP. Keep a single bounded request in
//! flight, even when the owner switches tabs faster than the archive replies.
use crate::{
    history::{Metric, Window},
    nav::Page,
    screen::Mode,
    system::Power,
    Egui, Result,
};
use serde_json::Value;
use std::{
    thread::{Builder, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Query {
    session: u64,
    metric: Metric,
    window: Window,
    quarter: i64,
}

struct Job {
    query: Option<Query>,
    worker: JoinHandle<(String, Option<Value>)>,
}

#[derive(Default)]
pub struct Loader {
    job: Option<Job>,
    retry: Option<(Query, Instant)>,
}

impl Loader {
    pub fn poll(
        &mut self,
        ui: &mut Egui,
        now: Instant,
        get: impl FnOnce(&str) -> Result<Value> + Send + 'static,
    ) -> bool {
        if ui.nav.page == Page::Sensors {
            ui.clear_history();
        }
        let wanted = ui
            .history_request()
            .filter(|_| ui.nav.screen.mode == Mode::Active && ui.nav.power == Power::Closed)
            .map(|window| Query {
                session: ui.nav.history_session(),
                metric: ui.nav.history_metric(),
                window,
                quarter: ui.history_quarter(),
            });
        let loading = ui.history_loading;
        ui.history_loading = wanted.is_some();
        let changed = loading != ui.history_loading;
        if let Some(job) = &mut self.job {
            // Invalidate permanently, even if the user goes A -> B -> A.
            if job.query != wanted {
                job.query = None;
            }
            if !job.worker.is_finished()
                || (job.query.is_some() && (ui.nav.touching() || ui.nav.motion.coasting()))
            {
                return changed;
            }
            let job = self.job.take().unwrap();
            let reply = job.worker.join();
            if let Some(query) = job.query {
                let Ok((path, data)) = reply else {
                    return self.failed(ui, query, now);
                };
                // The month boundaries can change within a UTC quarter.
                // Rebuild the 31 midnights only when a response arrives.
                if path == ui.history_path(query.window) {
                    let Some(data) = data.filter(|data| {
                        data["now_ms"]
                            .as_i64()
                            .is_some_and(|t| t.div_euclid(Window::Day.step()) == query.quarter)
                    }) else {
                        return self.failed(ui, query, now);
                    };
                    // A boundary can be visible before the station commits
                    // the latest slot. Keep the previous graph while it writes.
                    if data["history_pending"] == true {
                        self.retry = Some((query, now + Duration::from_secs(2)));
                        return changed;
                    }
                    if ui.set_history(&data).is_err() {
                        return self.failed(ui, query, now);
                    }
                    ui.history_loading = false;
                    return true;
                }
            }
        }
        let Some(query) = wanted else {
            self.retry = None;
            return changed;
        };
        if self
            .retry
            .is_some_and(|(key, until)| key == query && now < until)
        {
            // Preserve the spinner for a pending write and the error for a
            // failed request. Neither needs a repaint until the next attempt.
            ui.history_loading = loading;
            return false;
        }
        self.retry = None;
        let path = ui.history_path(query.window);
        let Ok(worker) = Builder::new().name("history".into()).spawn(move || {
            let response = get(&path).ok();
            (path, response)
        }) else {
            return self.failed(ui, query, now);
        };
        self.job = Some(Job {
            query: Some(query),
            worker,
        });
        changed
    }

    fn failed(&mut self, ui: &mut Egui, query: Query, now: Instant) -> bool {
        ui.clear_history_window();
        ui.history_loading = false;
        self.retry = Some((query, now + Duration::from_secs(2)));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::touch::Pointer;
    use serde_json::json;
    use std::sync::mpsc;

    const T: i64 = 90_000_000;
    fn state(now: i64) -> Value {
        json!({"version":1,"now_ms":now,"sensors":{},"history_day_offset":true})
    }
    fn day(now: i64, slot: usize) -> Value {
        let mut data = json!({"window":"24h","now_ms":now,"end_ms":now,"step_ms":900000,
            "simulated":false,"sensors":{"co2":vec![Value::Null;96]}});
        data["sensors"]["co2"][slot] = json!(710);
        data
    }
    fn frame() -> Egui {
        let mut ui = Egui::new().unwrap();
        ui.update(&state(T)).unwrap();
        ui.nav.open_history(Window::Day);
        ui
    }
    fn unexpected(_: &str) -> Result<Value> {
        panic!("unexpected fetch")
    }
    fn done(loader: &Loader) {
        let until = Instant::now() + Duration::from_secs(3);
        while !loader.job.as_ref().unwrap().worker.is_finished() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn pending_quarter_is_retried_without_caching_a_temporary_gap() {
        let mut ui = frame();
        let mut loader = Loader::default();
        let now = Instant::now();
        let next = T + 900_000;
        ui.set_history(&day(T, 95)).unwrap();
        ui.update(&state(next)).unwrap();
        loader.poll(&mut ui, now, move |_| {
            let mut response = day(next, 94);
            response["history_pending"] = json!(true);
            Ok(response)
        });
        done(&loader);
        loader.poll(&mut ui, now, unexpected);
        assert_eq!(ui.history_request(), Some(Window::Day));
        loader.poll(&mut ui, now + Duration::from_millis(100), unexpected);
        assert!(loader.job.is_none());
        assert!(ui.history_loading);
        loader.poll(&mut ui, now + Duration::from_secs(2), move |_| {
            Ok(day(next, 95))
        });
        done(&loader);
        loader.poll(&mut ui, now + Duration::from_secs(2), unexpected);
        assert_eq!(ui.history_request(), None);
        assert_eq!(ui.nav.cursor, 95);
        assert!(!ui.history_loading);
    }

    #[test]
    fn pending_month_retries_but_a_confirmed_gap_is_cached() {
        let mut ui = frame();
        ui.nav.open_history(Window::Month);
        let mut loader = Loader::default();
        let now = Instant::now();
        let mut response = json!({"window":"30d","now_ms":T,"end_ms":75_600_000,
            "step_ms":86_400_000,"simulated":false,"sensors":{"co2":vec![Value::Null;30]}});
        let confirmed = response.clone();
        response["history_pending"] = json!(true);
        loader.poll(&mut ui, now, move |_| Ok(response));
        done(&loader);
        loader.poll(&mut ui, now, unexpected);
        assert_eq!(ui.history_request(), Some(Window::Month));
        let later = now + Duration::from_secs(2);
        loader.poll(&mut ui, later, move |_| Ok(confirmed));
        done(&loader);
        loader.poll(&mut ui, later, unexpected);
        assert_eq!(ui.history_request(), None);
        assert!(!ui.history_loading);
    }

    #[test]
    fn tab_roundtrip_preserves_both_positions_and_refreshes_the_hidden_quarter() {
        let mut ui = frame();
        let tap = |ui: &mut Egui, x, y| {
            for down in [true, false] {
                ui.nav.input(Pointer::button(x, y, down));
            }
        };
        ui.set_history(&day(T, 83)).unwrap();
        ui.nav.scroll = 680.5;
        tap(&mut ui, 302., 415.);
        let selected = (ui.nav.cursor, ui.nav.scroll);
        assert_eq!(selected.0, 35); // Intentionally select a gap.
        tap(&mut ui, 525., 660.);
        assert_eq!(ui.history_request(), Some(Window::Month));
        ui.set_history(&json!({"window":"30d","now_ms":T,"end_ms":75_600_000,
            "step_ms":86_400_000,"simulated":false,"sensors":{"co2":vec![Value::Null;30]}}))
            .unwrap();
        ui.nav.scroll = 1100.25;
        tap(&mut ui, 330., 415.);
        let monthly = (ui.nav.cursor, ui.nav.scroll);
        tap(&mut ui, 660., 60.);
        assert_eq!(ui.nav.page, Page::Legend);
        tap(&mut ui, 60., 60.);
        tap(&mut ui, 180., 660.);
        assert_eq!((ui.nav.cursor, ui.nav.scroll), selected);
        assert_eq!(ui.history_request(), None);
        tap(&mut ui, 525., 660.);
        assert_eq!((ui.nav.cursor, ui.nav.scroll), monthly);
        assert_eq!(ui.history_request(), None);
        ui.update(&state(T + 900_000)).unwrap();
        tap(&mut ui, 180., 660.);
        assert_eq!(ui.history_request(), Some(Window::Day));
        ui.set_history(&day(T + 900_000, 82)).unwrap();
        assert_eq!((ui.nav.cursor, ui.nav.scroll), (34, 654.5));
        tap(&mut ui, 60., 60.);
        ui.nav.open_history(Window::Day);
        assert_eq!(ui.history_request(), Some(Window::Day));
        ui.set_history(&day(T + 900_000, 82)).unwrap();
        assert_eq!(ui.nav.cursor, 82);
        tap(&mut ui, 525., 660.);
        assert_eq!(
            (ui.nav.cursor, ui.nav.scroll),
            (29, Window::Month.max_scroll())
        );
    }

    #[test]
    fn reopening_the_same_metric_before_polling_rejects_the_previous_session() {
        let mut ui = frame();
        let mut loader = Loader::default();
        let now = Instant::now();
        loader.poll(&mut ui, now, |_| Ok(day(T, 83)));
        done(&loader);
        ui.nav.open_history(Window::Day);
        loader.poll(&mut ui, now, |_| Ok(day(T, 71)));
        assert_eq!(ui.nav.cursor, 95);
        done(&loader);
        loader.poll(&mut ui, now, unexpected);
        assert_eq!(ui.nav.cursor, 71);
    }

    #[test]
    fn failed_month_request_leaves_the_day_intact() {
        let mut ui = frame();
        let mut loader = Loader::default();
        let now = Instant::now();
        ui.set_history(&day(T, 70)).unwrap();
        for down in [true, false] {
            ui.nav.input(Pointer::button(525., 660., down));
        }
        loader.poll(&mut ui, now, |_| Err("offline".into()));
        done(&loader);
        assert!(loader.poll(&mut ui, now, unexpected));
        for down in [true, false] {
            ui.nav.input(Pointer::button(180., 660., down));
        }
        assert_eq!(ui.history_request(), None);
        assert_eq!(ui.nav.cursor, 70);
    }

    #[test]
    fn slow_archive_does_not_block_touch_and_old_reply_cannot_win_a_tab_roundtrip() {
        let mut ui = frame();
        let now = Instant::now();
        let (send, wait) = mpsc::channel();
        let mut loader = Loader::default();
        assert!(loader.poll(&mut ui, now, move |path| {
            assert_eq!(path, "v1/history/24h");
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
            Ok(day(T, 81))
        }));
        let mut pixels = vec![[0; 4]; crate::SIDE * crate::SIDE];
        for (x, expected) in [(525., Window::Month), (180., Window::Day)] {
            for down in [true, false] {
                ui.nav.input(Pointer::button(x, 660., down));
            }
            loader.poll(&mut ui, now, unexpected);
            ui.render(&mut pixels).unwrap();
            assert!(ui.history_loading);
            assert_eq!(ui.history_request(), Some(expected));
            assert_eq!(ui.nav.cursor, expected.count() - 1);
        }
        send.send(()).unwrap();
        done(&loader);
        loader.poll(&mut ui, now, |_| Ok(day(T, 87)));
        assert_eq!(ui.nav.cursor, 95);
        done(&loader);
        assert!(loader.poll(&mut ui, now, unexpected));
        assert_eq!(ui.nav.cursor, 87);
        assert!(!ui.history_loading);
        assert_eq!(ui.history_request(), None);
        assert!(!loader.poll(&mut ui, now, unexpected));
    }

    #[test]
    fn received_quarter_waits_for_both_finger_and_coast_to_stop() {
        let mut ui = frame();
        ui.set_history(&day(T, 88)).unwrap();
        ui.update(&state(T + 900_000)).unwrap();
        let mut loader = Loader::default();
        let now = Instant::now();
        loader.poll(&mut ui, now, |_| Ok(day(T + 900_000, 87)));
        done(&loader);
        ui.nav
            .input_at(Pointer::button(290., 340., true), Duration::from_millis(10));
        assert!(!loader.poll(&mut ui, now, unexpected));
        ui.nav.input_at(
            Pointer::button(365., 340., false),
            Duration::from_millis(110),
        );
        assert!(ui.nav.motion.coasting());
        assert!(!loader.poll(&mut ui, now, unexpected));
        ui.nav.tick_ui(Duration::from_millis(800));
        assert!(!ui.nav.motion.coasting());
        let index = ui.nav.cursor;
        let x = Window::Day.center(index, ui.nav.scroll);
        assert!(loader.poll(&mut ui, now, unexpected));
        assert_eq!(ui.nav.cursor, index - 1);
        assert_eq!(Window::Day.center(ui.nav.cursor, ui.nav.scroll), x);
        assert_eq!(ui.history_request(), None);
    }

    #[test]
    fn failure_has_a_backoff_and_closing_or_losing_time_discards_the_reply() {
        let mut ui = frame();
        let mut loader = Loader::default();
        let now = Instant::now();
        loader.poll(&mut ui, now, |_| Err("no service".into()));
        done(&loader);
        assert!(loader.poll(&mut ui, now, unexpected));
        assert!(!ui.history_loading);
        assert!(!loader.poll(&mut ui, now + Duration::from_millis(1999), unexpected));
        let next = now + Duration::from_secs(2);
        for exit in [false, true] {
            assert!(loader.poll(&mut ui, next, |_| Ok(day(T, 82))));
            done(&loader);
            if exit {
                ui.nav.page = Page::Sensors;
            } else {
                ui.nav.sync_display_time(None);
            }
            assert!(loader.poll(&mut ui, next, unexpected));
            assert!(!ui.history_loading);
            assert_eq!(ui.nav.cursor, 95);
            ui.update(&state(T)).unwrap();
            ui.nav.open_history(Window::Day);
            assert_eq!(ui.history_request(), Some(Window::Day));
        }
    }

    #[test]
    fn a_changed_calendar_and_quarter_invalidate_pending_requests() {
        let mut ui = frame();
        let mut loader = Loader::default();
        let now = Instant::now();
        loader.poll(&mut ui, now, |_| Ok(day(T, 80)));
        done(&loader);
        ui.update(&state(T + 900_000)).unwrap();
        loader.poll(&mut ui, now, |_| Ok(day(T + 900_000, 85)));
        done(&loader);
        assert_eq!(ui.nav.cursor, 95);
        loader.poll(&mut ui, now, unexpected);
        assert_eq!(ui.nav.cursor, 85);
        ui.nav.open_history(Window::Month);
        loader.poll(&mut ui, now, |_| Err("old zone".into()));
        done(&loader);
        ui.nav.screen.prefs.clock.offset_min = 345;
        loader.poll(&mut ui, now, |path| {
            assert_eq!(path, "v1/history/30d?day_offset_s=20700");
            Ok(
                json!({"window":"30d","day_offset_s":20700,"now_ms":T+900_000,
                "end_ms":65_700_000,"simulated":false,"step_ms":86400000,
                "sensors":{"co2":vec![Value::Null;30]}}),
            )
        });
        done(&loader);
        assert!(loader.poll(&mut ui, now, unexpected));
        assert_eq!(ui.history_request(), None);
    }
}
