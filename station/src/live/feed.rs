//! Only physical samples, using the same wire fields as the dashboard.
use super::{
    clock::{Stamp, SyncReport},
    particles,
    voc::Progress,
};
use crate::{
    history::archive::Values,
    mqtt::Frame,
    sensors::indices::Indices,
    simulation::{Reading, Sensors, Status},
};
use serde::Serialize;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Serialize)]
pub struct Compensation {
    #[serde(flatten)]
    pub(super) humidity: super::voc::Humidity,
    pub(super) humidity_failures: u64,
    pub(super) heat_restored_after_s: Option<u64>,
    pub(super) heat: Option<crate::sensors::trh::Heat>,
}

#[derive(Clone, Copy, Serialize)]
pub struct Snapshot {
    pub version: u8,
    pub simulated: bool,
    pub source: &'static str,
    pub now_ms: u64,
    pub clock_available: bool,
    pub clock_trusted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_sync: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_sync_source: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_sync_error: Option<&'static str>,
    // Diagnostics are for /health only. Keep the LCD and MQTT payloads unchanged.
    #[serde(skip)]
    pub compensation: Option<Compensation>,
    pub history_day_offset: bool,
    pub history_day_starts: bool,
    pub history_display: bool,
    #[serde(skip)]
    pub history_pending: bool,
    pub sensors: Sensors,
    pub indices: Indices,
}

impl From<Snapshot> for Frame {
    fn from(s: Snapshot) -> Self {
        Self {
            now_ms: s.now_ms,
            sensors: s.sensors,
            scenario: None,
        }
    }
}

#[derive(Clone, Copy)]
struct State {
    updated: Instant,
    pm25_at: Instant,
    at: u64,
    history_quarter: Option<u64>,
    clock_trusted: bool,
    channels: [Reading; 4],
    pm25: Reading,
    time_sync: Option<SyncReport>,
    compensation: Option<Compensation>,
    staged: Option<Staged>,
    // Advances with every published cycle.
    generation: u64,
}

#[derive(Clone, Copy)]
struct Staged {
    pm25: Reading,
    observed: Instant,
    time_sync: Option<SyncReport>,
    compensation: Option<Compensation>,
}

pub struct Feed(Mutex<State>);

fn empty(unit: &'static str, status: Status) -> Reading {
    Reading {
        status,
        powered: status != Status::Disabled,
        unit,
        raw: None,
        value: None,
        sampled_ms: None,
        age_ms: None,
        period_ms: 2000,
        stale_after_ms: 6000,
        remaining_ms: 0,
        startup_ms: None,
        pm25_run: None,
        polls: 0,
        failures: 0,
        error: None,
    }
}

impl Default for Feed {
    fn default() -> Self {
        let updated = Instant::now();
        Self(Mutex::new(State {
            updated,
            pm25_at: updated,
            at: 0,
            history_quarter: None,
            clock_trusted: false,
            channels: ["ppm", "°C", "%", "ppb"].map(|u| empty(u, Status::Initializing)),
            pm25: empty("μg/m³", Status::Disabled),
            time_sync: None,
            compensation: None,
            staged: None,
            generation: 0,
        }))
    }
}

impl Feed {
    // The snapshot clock extrapolates between polls, so it can already be
    // in the next quarter while the collector is still sampling or writing.
    pub(super) fn history_processed(&self, ms: u64) {
        self.0.lock().unwrap().history_quarter = Some(ms / crate::archive::STEP);
    }

    /// Stage the independent UART reading. Publish it atomically with the
    /// next cycle so HTTP and MQTT see the same clock for all five channels.
    pub(super) fn stage(
        &self,
        pm25: Reading,
        observed: Instant,
        time_sync: Option<SyncReport>,
        compensation: Option<Compensation>,
    ) {
        self.0.lock().unwrap().staged = Some(Staged {
            pm25,
            observed,
            time_sync,
            compensation,
        });
    }

    pub(super) fn push(
        &self,
        stamp: Stamp,
        values: Values,
        raw: Values,
        failures: [u8; 3],
        climate_run: u32,
        progress: Progress,
    ) {
        let mut state = self.0.lock().unwrap();
        state.updated = Instant::now();
        state.generation += 1;
        let at = stamp.ms;
        state.at = at;
        state.clock_trusted = stamp.trusted;
        state.compensation = None;
        if let Some(staged) = state.staged.take() {
            state.time_sync = staged.time_sync;
            state.compensation = staged.compensation;
            state.pm25 = staged.pm25;
            state.pm25_at = staged.observed;
        }
        let [climate, voc, co2] = failures;
        for (i, c) in state.channels.iter_mut().enumerate() {
            let failed = [co2, climate, climate, voc][i];
            c.polls += 1;
            c.failures = failed.into();
            c.error = (failed > 0).then_some("sensor_read");
            c.remaining_ms = match i {
                1 | 2 => 20u32.saturating_sub(climate_run) as u64 * 2000,
                3 => match progress {
                    Progress::Initializing(left) | Progress::Preparing { left, .. } => {
                        left.as_millis() as u64
                    }
                    Progress::Ready => 0,
                },
                _ => 0,
            };
            c.value = values[i];
            c.raw = raw[i].filter(|_| values[i].is_some());
            c.status = if c.value.is_some() {
                c.sampled_ms = stamp.persisted();
                Status::Collecting
            } else if failed > 0 {
                Status::Abnormal
            } else if i == 3 && matches!(progress, Progress::Initializing(_)) {
                Status::Initializing
            } else {
                Status::Preparing
            };
            c.startup_ms = match (i, c.status, progress) {
                (3, Status::Initializing, Progress::Initializing(_)) => {
                    Some(crate::lifecycle::TvocStart::Initialize.delay().as_millis() as u64)
                }
                (3, Status::Preparing, Progress::Preparing { total, .. }) => {
                    Some(total.as_millis() as u64)
                }
                _ => None,
            };
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_with(|_| particles::settings())
    }

    /// MQTT checks every 100 ms. Cache only the PM setting so every report
    /// uses the current age of each reading, including during a stalled poll.
    pub fn publisher(self: Arc<Self>) -> impl Fn() -> Snapshot + Send + Sync {
        self.publisher_with(
            super::profile::DISPLAY,
            particles::settings,
            Duration::from_secs(2),
        )
    }

    fn publisher_with(
        self: Arc<Self>,
        path: impl AsRef<Path> + Send + Sync,
        current: impl Fn() -> Option<u64> + Send + Sync,
        refresh: Duration,
    ) -> impl Fn() -> Snapshot + Send + Sync {
        let cache = Mutex::new(None::<(_, Instant, Option<u64>)>);
        move || {
            self.snapshot_with(|generation| {
                let mut cache = cache.lock().unwrap();
                // The panel commits by rename. Also invalidate on changes to
                // the file or the permissions checked by profile::read.
                let Ok(m) = fs::symlink_metadata(&path) else {
                    *cache = None;
                    return None;
                };
                let key = (
                    generation,
                    m.dev(),
                    m.ino(),
                    m.ctime(),
                    m.ctime_nsec(),
                    m.len(),
                    m.mode(),
                    m.uid(),
                    m.nlink(),
                );
                if let Some((saved, at, run)) = *cache {
                    if saved == key && at.elapsed() < refresh {
                        return run;
                    }
                }
                let run = current();
                *cache = Some((key, Instant::now(), run));
                run
            })
        }
    }

    fn snapshot_with(&self, current: impl FnOnce(u64) -> Option<u64>) -> Snapshot {
        // Release the station lock before checking the committed panel profile.
        // A report, reconnect or HTTP request can arrive between two polls.
        let state = *self.0.lock().unwrap();
        let mut pm25 = state.pm25;
        if pm25.pm25_run.is_some() {
            pm25 = particles::for_request(pm25, current(state.generation));
        }
        let at = Instant::now();
        let elapsed = at.duration_since(state.updated).as_millis() as u64;
        let now = if state.at == 0 {
            0
        } else {
            state.at.saturating_add(elapsed)
        };
        // UART age was measured before the I²C/S8 reads, not at publication.
        let pm_elapsed = at.duration_since(state.pm25_at).as_millis() as u64;
        pm25.age_ms = pm25
            .age_ms
            .map(|age| age.saturating_add(pm_elapsed))
            .or_else(|| pm25.sampled_ms.and_then(|t| now.checked_sub(t)));
        pm25.remaining_ms = pm25.remaining_ms.saturating_sub(pm_elapsed);
        if pm25.status == Status::Collecting
            && pm25.age_ms.is_none_or(|age| age >= pm25.stale_after_ms)
        {
            pm25.status = Status::Stale;
            pm25.raw = None;
            pm25.value = None;
            pm25.error = Some("poll_stalled");
        }
        // Keep relative ages and live values for the LCD. MQTT requires a
        // confirmed sample timestamp and therefore publishes no guessed dates.
        if !state.clock_trusted {
            pm25.sampled_ms = None;
        }
        let [co2, temperature, humidity, tvoc] = state.channels.map(|mut c| {
            c.age_ms = if c.value.is_some() {
                Some(elapsed)
            } else {
                c.sampled_ms.and_then(|t| now.checked_sub(t))
            };
            if !state.clock_trusted {
                c.sampled_ms = None;
            }
            c.remaining_ms = c.remaining_ms.saturating_sub(elapsed);
            if elapsed >= c.stale_after_ms {
                c.status = Status::Stale;
                c.startup_ms = None;
                c.raw = None;
                c.value = None;
                c.error = Some("poll_stalled");
            }
            c
        });
        let sensors = Sensors {
            co2,
            temperature,
            humidity,
            tvoc,
            pm25,
        };
        Snapshot {
            version: 1,
            simulated: false,
            source: "direct",
            now_ms: now,
            clock_available: state.at != 0,
            clock_trusted: state.clock_trusted,
            time_sync: state.time_sync.map(|s| s.status),
            time_sync_source: state.time_sync.and_then(|s| s.source),
            time_sync_error: state.time_sync.and_then(|s| s.error),
            compensation: state.compensation.filter(|_| elapsed < tvoc.stale_after_ms),
            history_day_offset: true,
            history_day_starts: true,
            history_display: true,
            history_pending: state.clock_trusted
                && state.history_quarter != Some(now / crate::archive::STEP),
            sensors,
            indices: sensors.indices(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn history_waits_for_processing_even_if_live_time_crosses_a_quarter_first() {
        let feed = Feed::default();
        let midnight = 1_797_454_800_000;
        let push = |t| {
            feed.push(
                Stamp::confirmed(t),
                [Some(1.); 4],
                [Some(1.); 4],
                [0; 3],
                20,
                Progress::Ready,
            )
        };
        push(midnight - 2000);
        feed.history_processed(midnight - 2000);
        assert!(!feed.snapshot().history_pending);
        // The API keeps time between readings while SQLite still has yesterday.
        feed.0.lock().unwrap().updated = Instant::now() - Duration::from_secs(3);
        assert!(feed.snapshot().history_pending);
        push(midnight + 1000);
        assert!(feed.snapshot().history_pending);
        push(midnight + 3000);
        assert!(feed.snapshot().history_pending);
        feed.history_processed(midnight + 3000);
        let snapshot = feed.snapshot();
        assert!(!snapshot.history_pending);
        assert!(serde_json::json!(snapshot).get("history_pending").is_none());
    }

    #[test]
    fn compensation_reports_only_the_published_poll_and_expires_with_it() {
        use crate::live::voc::Humidity;
        use serde_json::json;
        let feed = Feed::default();
        let push = || {
            feed.push(
                Stamp::confirmed(10_000),
                [Some(1.); 4],
                [Some(1.); 4],
                [0; 3],
                20,
                Progress::Ready,
            )
        };
        let mut prior = serde_json::Value::Null;
        for (humidity, failures, expected) in [
            (Humidity::VersionUnknown, 0, "version_unknown"),
            (Humidity::Unsupported, 0, "unsupported"),
            (Humidity::Waiting, 0, "waiting"),
            (Humidity::Written(0), 0, "written"),
            (Humidity::WriteFailed(11484), 1, "write_failed"),
            (Humidity::Written(11484), 1, "written"),
        ] {
            feed.stage(
                empty("μg/m³", Status::Disabled),
                Instant::now(),
                None,
                Some(Compensation {
                    humidity,
                    humidity_failures: failures,
                    heat_restored_after_s: Some(1162),
                    heat: Some(crate::sensors::trh::Heat::default()),
                }),
            );
            assert_eq!(json!(feed.snapshot().compensation), prior);
            push();
            let snapshot = feed.snapshot();
            assert!(json!(snapshot).get("compensation").is_none());
            let report = json!(snapshot.compensation);
            assert_eq!(report["humidity_status"], expected);
            assert_eq!(report["humidity_failures"], failures);
            assert_eq!(report["heat_restored_after_s"], 1162);
            assert_eq!(report["heat"]["brightness"], 0.);
            match humidity {
                Humidity::Written(mg) | Humidity::WriteFailed(mg) => {
                    assert_eq!(report["humidity_mg_m3"], mg);
                }
                _ => assert!(report.get("humidity_mg_m3").is_none()),
            }
            prior = report;
        }
        feed.0.lock().unwrap().updated -= Duration::from_secs(6);
        assert!(feed.snapshot().compensation.is_none());
        push();
        assert!(feed.snapshot().compensation.is_none());
    }

    #[test]
    fn pm_changes_with_the_cycle_but_expires_on_its_own_clock() {
        let feed = Feed::default();
        let cycle = |at| {
            feed.push(
                Stamp::confirmed(at),
                [Some(1.); 4],
                [Some(1.); 4],
                [0; 3],
                20,
                Progress::Ready,
            )
        };
        let mut pm = empty("μg/m³", Status::Collecting);
        pm.sampled_ms = Some(9000);
        pm.value = Some(8.5);
        pm.raw = Some(6.);
        feed.stage(
            pm,
            Instant::now(),
            Some(SyncReport {
                status: "checking",
                source: None,
                error: None,
            }),
            None,
        );
        assert_eq!(feed.snapshot().time_sync, None);
        assert_eq!(feed.snapshot().sensors.pm25.status, Status::Disabled);
        cycle(10000);
        assert_eq!(feed.snapshot().time_sync, Some("checking"));
        let frame = Frame::from(feed.snapshot());
        assert_eq!(frame.sensors.pm25.value, Some(8.5));
        assert_eq!(frame.sensors.pm25.raw, Some(6.));
        assert_eq!(frame.sensors.pm25.age_ms, Some(frame.now_ms - 9000));
        cycle(15000);
        let s = feed.snapshot().sensors;
        assert_eq!(s.co2.status, Status::Collecting);
        assert_eq!(s.pm25.status, Status::Stale);
        assert_eq!(s.pm25.value, None);
        assert_eq!(s.pm25.raw, None);
        for status in [Status::Abnormal, Status::Preparing, Status::Disabled] {
            feed.stage(empty("μg/m³", status), Instant::now(), None, None);
            cycle(17000);
            feed.0.lock().unwrap().updated -= Duration::from_secs(8);
            assert_eq!(feed.snapshot().sensors.pm25.status, status);
        }
    }

    #[test]
    fn pm_changes_before_the_next_station_poll() {
        let feed = Feed::default();
        assert_eq!(
            feed.snapshot_with(|_| panic!()).sensors.pm25.status,
            Status::Disabled
        );
        publish_pm(&feed, 1, 200, Instant::now());
        let same = feed.snapshot_with(|_| Some(1));
        assert_eq!(same.sensors.pm25.value, Some(8.5));
        for (request, status) in [(None, Status::Disabled), (Some(2), Status::Preparing)] {
            let frame = Frame::from(feed.snapshot_with(|_| request));
            assert_eq!(frame.sensors.co2.value, Some(800.));
            let pm = frame.sensors.pm25;
            assert_eq!(pm.status, status);
            assert_eq!(pm.pm25_run, request);
            assert!(!pm.powered);
            assert_eq!(
                (pm.raw, pm.value, pm.sampled_ms, pm.age_ms),
                (None, None, None, None)
            );
        }
        publish_pm(&feed, 2, 100, Instant::now());
        assert_eq!(
            feed.snapshot_with(|_| Some(2)).sensors.pm25.value,
            Some(8.5)
        );
    }

    #[test]
    fn publisher_rechecks_age_and_profile_between_station_polls() {
        use std::os::unix::fs::PermissionsExt;
        crate::supervisor::shutdown::fixture("mqtt-pm", |_, dir| {
            let path = dir.join("display.json");
            let uid = fs::metadata(dir).unwrap().uid();
            let save = |enabled, run| {
                let next = dir.join("display.next");
                let data = serde_json::json!({"version":1,"pm25_enabled":enabled,"pm25_run":run});
                fs::write(&next, data.to_string()).unwrap();
                fs::set_permissions(&next, fs::Permissions::from_mode(0o600)).unwrap();
                fs::rename(next, &path).unwrap();
            };
            let feed = Arc::new(Feed::default());
            let latest = Arc::clone(&feed).publisher_with(
                &path,
                || particles::requested(crate::live::profile::read(&path, uid).as_deref()),
                Duration::from_secs(60),
            );
            save(true, 1);
            publish_pm(&feed, 1, 200, Instant::now());
            assert_eq!(latest().sensors.pm25.value, Some(8.5));
            feed.0.lock().unwrap().pm25_at -= Duration::from_secs(6);
            let s = latest().sensors;
            assert_eq!((s.pm25.status, s.pm25.value), (Status::Stale, None));
            assert_eq!(s.co2.status, Status::Collecting);

            publish_pm(&feed, 1, 200, Instant::now());
            assert_eq!(latest().sensors.pm25.value, Some(8.5));
            save(true, 2);
            let pm = latest().sensors.pm25;
            assert_eq!(
                (pm.status, pm.pm25_run, pm.value),
                (Status::Preparing, Some(2), None)
            );
            save(false, 2);
            assert_eq!(latest().sensors.pm25.status, Status::Disabled);
        });
    }

    #[test]
    fn publisher_reads_the_profile_once_per_cycle_or_refresh() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let feed = Arc::new(Feed::default());
        let reads = Arc::new(AtomicU32::new(0));
        let counter = Arc::clone(&reads);
        let latest = Arc::clone(&feed).publisher_with(
            std::env::current_exe().unwrap(),
            move || {
                counter.fetch_add(1, Ordering::Relaxed);
                Some(1)
            },
            Duration::from_millis(50),
        );
        publish_pm(&feed, 1, 200, Instant::now());
        for _ in 0..10 {
            assert_eq!(latest().sensors.pm25.value, Some(8.5));
        }
        assert_eq!(reads.load(Ordering::Relaxed), 1);
        publish_pm(&feed, 1, 100, Instant::now());
        let age = latest().sensors.pm25.age_ms.unwrap();
        assert!((100..1000).contains(&age), "{age}");
        latest();
        assert_eq!(reads.load(Ordering::Relaxed), 2);
        std::thread::sleep(Duration::from_millis(60));
        latest();
        assert_eq!(reads.load(Ordering::Relaxed), 3);
    }

    fn publish_pm(feed: &Feed, run: u64, age: u64, observed: Instant) {
        let pm = Reading {
            pm25_run: Some(run),
            sampled_ms: Some(10_000 - age),
            age_ms: Some(age),
            raw: Some(6.),
            value: Some(8.5),
            ..empty("μg/m³", Status::Collecting)
        };
        feed.stage(pm, observed, None, None);
        feed.push(
            Stamp::confirmed(10_000),
            [Some(800.); 4],
            [Some(800.); 4],
            [0; 3],
            20,
            Progress::Ready,
        );
    }

    #[test]
    fn pm_expires_while_other_sensors_are_still_being_read() {
        let feed = Feed::default();
        publish_pm(&feed, 0, 5500, Instant::now() - Duration::from_millis(1200));
        let frame = Frame::from(feed.snapshot_with(|_| Some(0)));
        assert_eq!(frame.sensors.co2.status, Status::Collecting);
        let pm = frame.sensors.pm25;
        assert!(pm.age_ms.unwrap() >= 6700, "{:?}", pm.age_ms);
        assert_eq!(pm.status, Status::Stale);
        assert_eq!(pm.sampled_ms, Some(4500));
        assert_eq!((pm.value, pm.raw), (None, None));
    }

    #[test]
    fn live_indices_follow_compensated_readings_without_requiring_an_rtc() {
        let feed = Feed::default();
        let raw = [Some(934.), Some(30.), Some(50.), None];
        feed.push(
            Stamp {
                ms: 0,
                trusted: false,
            },
            [Some(934.), Some(20.), Some(50.), None],
            raw,
            [0; 3],
            20,
            Progress::Ready,
        );
        let s = feed.snapshot();
        assert_eq!(s.sensors.temperature.sampled_ms, None);
        assert_eq!(s.indices.pmv, Some(-1));
        assert_eq!(s.indices.poa, Some(81));
        let mut mixed = s.sensors;
        mixed.humidity.age_ms = mixed.humidity.age_ms.map(|age| age + 1);
        assert_eq!(mixed.indices().pmv, None);
        mixed = s.sensors;
        mixed.humidity.sampled_ms = Some(10_000);
        assert_eq!(mixed.indices().pmv, None);
        feed.push(
            Stamp::confirmed(10_000),
            [Some(934.), None, None, None],
            raw,
            [1, 0, 0],
            0,
            Progress::Ready,
        );
        let s = feed.snapshot();
        assert_eq!(s.indices.pmv, None);
        assert_eq!(s.indices.poa, Some(81));
        feed.0.lock().unwrap().updated -= Duration::from_secs(6);
        assert_eq!(feed.snapshot().indices.poa, None);
    }

    #[test]
    fn hardware_masks_warmup_faults_and_stalls() {
        let feed = Feed::default();
        let raw = [Some(810.), Some(25.), Some(31.), Some(100.)];
        let ready = [Some(810.), Some(22.), Some(33.), None];
        feed.push(
            Stamp::confirmed(10000),
            ready,
            raw,
            [0; 3],
            20,
            Progress::Preparing {
                left: Duration::from_secs(60),
                total: Duration::from_secs(90),
            },
        );
        let s = feed.snapshot();
        assert!(!s.simulated);
        assert_eq!(s.sensors.tvoc.raw, None);
        assert_eq!(s.sensors.tvoc.status, Status::Preparing);
        assert_eq!(s.sensors.tvoc.startup_ms, Some(90_000));
        assert!(s.sensors.tvoc.remaining_ms <= 60_000);
        assert_eq!(s.sensors.pm25.status, Status::Disabled);
        assert_eq!(s.sensors.temperature.value, Some(22.));
        assert_eq!(s.sensors.temperature.raw, Some(25.));
        feed.push(
            Stamp::confirmed(12000),
            [None, Some(22.), Some(33.), Some(100.)],
            raw,
            [0, 0, 1],
            21,
            Progress::Ready,
        );
        let frame = feed.snapshot();
        assert_eq!(frame.indices.poa, None);
        assert_eq!(frame.indices.pmv, Some(0));
        let s = frame.sensors;
        assert_eq!(s.co2.status, Status::Abnormal);
        assert_eq!(s.co2.sampled_ms, Some(10000));
        assert_eq!(s.co2.value, None);
        assert_eq!(s.tvoc.status, Status::Collecting);
        assert_eq!(s.tvoc.startup_ms, None);
        feed.0.lock().unwrap().updated -= Duration::from_secs(7);
        let s = feed.snapshot().sensors;
        assert_eq!(s.tvoc.status, Status::Stale);
        assert_eq!(s.tvoc.value, None);
        assert_eq!(s.pm25.status, Status::Disabled);
    }
}
