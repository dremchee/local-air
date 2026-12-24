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
    feed.0.lock().unwrap().rewind(Duration::from_secs(6));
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
            rtc_saved: Some(true),
        }),
        None,
    );
    assert_eq!(feed.snapshot().time_sync, None);
    assert_eq!(feed.snapshot().sensors.pm25.status, Status::Disabled);
    cycle(10000);
    assert_eq!(feed.snapshot().time_sync, Some("checking"));
    assert_eq!(feed.snapshot().rtc_saved, Some(true));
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
        feed.0.lock().unwrap().rewind(Duration::from_secs(8));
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
    assert_eq!(crate::model::indices(&mixed).pmv, None);
    mixed = s.sensors;
    mixed.humidity.sampled_ms = Some(10_000);
    assert_eq!(crate::model::indices(&mixed).pmv, None);
    feed.push(
        Stamp::confirmed(10_000),
        [Some(934.), None, None, None],
        raw,
        [1, 0, 0],
        0,
        Progress::Ready,
    );
    // A single SHT3x error keeps the previous pair with one shared age.
    let s = feed.snapshot();
    assert_eq!(s.sensors.temperature.error, Some("sensor_read"));
    assert_eq!(s.sensors.temperature.age_ms, s.sensors.humidity.age_ms);
    assert_eq!(s.indices.pmv, Some(-1));
    assert_eq!(s.indices.poa, Some(81));
    feed.0.lock().unwrap().rewind(Duration::from_secs(6));
    let s = feed.snapshot();
    assert_eq!((s.indices.pmv, s.indices.poa), (None, None));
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
    assert_eq!(frame.indices.poa, Some(84));
    assert_eq!(frame.indices.pmv, Some(0));
    let s = frame.sensors;
    // One failed S8 read: the previous sample keeps its own time.
    assert_eq!(s.co2.status, Status::Collecting);
    assert_eq!(s.co2.error, Some("sensor_read"));
    assert_eq!(s.co2.sampled_ms, Some(10000));
    assert_eq!(s.co2.value, Some(810.));
    assert_eq!(s.tvoc.status, Status::Collecting);
    assert_eq!(s.tvoc.startup_ms, None);
    feed.0.lock().unwrap().rewind(Duration::from_secs(7));
    let s = feed.snapshot().sensors;
    assert_eq!(s.tvoc.status, Status::Stale);
    assert_eq!(s.tvoc.value, None);
    assert_eq!(s.pm25.status, Status::Disabled);
}

fn value(v: f32) -> Sample {
    Sample {
        value: Some(v),
        raw: Some(v),
        failures: 0,
        remaining_ms: 0,
        progress: Progress::Ready,
    }
}

fn failure(n: u8) -> Sample {
    Sample {
        value: None,
        raw: None,
        failures: n,
        remaining_ms: 0,
        progress: Progress::Ready,
    }
}

#[test]
fn each_channel_keeps_the_time_of_its_own_sample() {
    // SnowApp on 15 December: CO2 1422 ms and climate 365 ms old at 14:30.
    const T: u64 = 1_797_336_000_000;
    let feed = Feed::default();
    let o = Instant::now();
    feed.tick(
        Stamp::confirmed(T),
        empty("μg/m³", Status::Disabled),
        o,
        None,
    );
    feed.sample(CO2, o - Duration::from_millis(1422), value(828.));
    feed.sample(TEMPERATURE, o - Duration::from_millis(365), value(22.8));
    let s = feed.snapshot();
    assert_eq!(s.cycle, 1);
    assert_eq!(s.sensors.co2.sampled_ms, Some(T - 1422));
    assert_eq!(s.sensors.temperature.sampled_ms, Some(T - 365));
    assert!(s.sensors.co2.age_ms.unwrap() >= 1422);
    let gap = s.sensors.co2.age_ms.unwrap() - s.sensors.temperature.age_ms.unwrap();
    assert_eq!(gap, 1057);
    assert_eq!(feed.values_at(o), [Some(828.), Some(22.8), None, None]);
    feed.tick(
        Stamp::confirmed(T + 2000),
        empty("μg/m³", Status::Disabled),
        o,
        None,
    );
    assert_eq!(feed.snapshot().cycle, 2);
}

#[test]
fn a_stalled_runner_hides_only_its_own_channel() {
    let feed = Feed::default();
    let o = Instant::now();
    for i in 0..4 {
        feed.sample(i, o, value(10. + i as f32));
    }
    {
        let mut state = feed.0.lock().unwrap();
        state.polled[CO2] -= Duration::from_secs(6);
        state.seen[CO2] = state.seen[CO2].map(|t| t - Duration::from_secs(6));
    }
    let s = feed.snapshot().sensors;
    assert_eq!((s.co2.status, s.co2.value), (Status::Stale, None));
    assert_eq!(s.co2.error, Some("poll_stalled"));
    for c in [s.temperature, s.humidity, s.tvoc] {
        assert_eq!(c.status, Status::Collecting);
        assert!(c.value.is_some());
    }
    assert_eq!(feed.values_at(Instant::now())[CO2], None);
    // A new valid sample restores the number automatically.
    feed.sample(CO2, Instant::now(), value(900.));
    assert_eq!(feed.snapshot().sensors.co2.value, Some(900.));
}

#[test]
fn failures_never_renew_a_sample_and_expire_it_as_abnormal() {
    let feed = Feed::default();
    let o = Instant::now();
    feed.sample(CO2, o - Duration::from_millis(5000), value(800.));
    feed.sample(CO2, o - Duration::from_millis(3000), failure(1));
    feed.sample(CO2, o - Duration::from_millis(1000), failure(2));
    let s = feed.snapshot().sensors.co2;
    assert_eq!(
        (s.status, s.value, s.failures),
        (Status::Collecting, Some(800.), 2)
    );
    assert!(s.age_ms.unwrap() >= 5000);
    feed.sample(CO2, o + Duration::from_millis(1000), failure(3));
    thread_sleep_until(o + Duration::from_millis(1001));
    let s = feed.snapshot().sensors.co2;
    assert_eq!((s.status, s.value, s.raw), (Status::Abnormal, None, None));
    assert_eq!(s.error, Some("sensor_read"));
    // Before the first value a few misses are a warm-up, a run is a fault.
    for n in 1..6 {
        feed.sample(TVOC, o, failure(n));
        assert_eq!(feed.snapshot().sensors.tvoc.status, Status::Preparing);
    }
    feed.sample(TVOC, o, failure(6));
    assert_eq!(feed.snapshot().sensors.tvoc.status, Status::Abnormal);
}

fn thread_sleep_until(t: Instant) {
    std::thread::sleep(t.saturating_duration_since(Instant::now()));
}

#[test]
fn history_takes_the_last_sample_at_or_before_the_boundary() {
    let feed = Feed::default();
    let o = Instant::now();
    feed.sample(CO2, o, value(800.));
    feed.sample(CO2, o + Duration::from_millis(2000), value(810.));
    feed.sample(HUMIDITY, o + Duration::from_millis(500), value(40.));
    // A late write excludes the newer sample and keeps the one before it.
    assert_eq!(
        feed.values_at(o + Duration::from_millis(1000))[CO2],
        Some(800.)
    );
    assert_eq!(
        feed.values_at(o + Duration::from_millis(2000))[CO2],
        Some(810.)
    );
    assert_eq!(feed.values_at(o - Duration::from_millis(1)), [None; 4]);
    // Each channel ages out on its own, and only that channel is missing.
    let late = feed.values_at(o + Duration::from_millis(6600));
    assert_eq!(late, [Some(810.), None, None, None]);
    assert_eq!(feed.values_at(o + Duration::from_millis(8000)), [None; 4]);
    // Warm-up or a reset clears the channel, including the previous sample.
    feed.sample(CO2, o + Duration::from_millis(2500), failure(0));
    assert_eq!(feed.values_at(o + Duration::from_millis(2500))[CO2], None);
}
