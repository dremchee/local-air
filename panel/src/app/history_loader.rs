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
        if ui.app.navigation.page == Page::Sensors {
            ui.app.clear_history();
        }
        let wanted = ui
            .history_request()
            .filter(|_| ui.app.screen.mode == Mode::Active && ui.app.power == Power::Closed)
            .map(|window| Query {
                session: ui.app.history.session(),
                metric: ui.app.history_metric(),
                window,
                quarter: ui.history_quarter(),
            });
        let loading = ui.app.history.loading;
        ui.app.history.loading = wanted.is_some();
        let changed = loading != ui.app.history.loading;
        if let Some(job) = &mut self.job {
            // Invalidate permanently, even if the user goes A -> B -> A.
            if job.query != wanted {
                job.query = None;
            }
            if !job.worker.is_finished()
                || (job.query.is_some()
                    && (ui.app.touching() || ui.app.navigation.motion.coasting()))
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
                    ui.app.history.loading = false;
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
            ui.app.history.loading = loading;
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
        ui.app.clear_history_window();
        ui.app.history.loading = false;
        self.retry = Some((query, now + Duration::from_secs(2)));
        true
    }
}

#[cfg(test)]
mod tests;
