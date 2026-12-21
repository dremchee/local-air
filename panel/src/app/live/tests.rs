use super::*;
use crate::{app::measurements::decode_state, Preview, SIDE};
use serde_json::{json, Value};

fn live(frame: Value, observed: Instant) -> Live {
    Live::new(StationState::decode(&frame).unwrap(), observed)
}

fn receive(live: &mut Live, frame: Value, observed: Instant, countdown: bool) -> bool {
    live.receive(StationState::decode(&frame).unwrap(), observed, countdown)
}

const MS: fn(u64) -> Duration = Duration::from_millis;

fn state(poll: u64, pm_age: u64) -> Value {
    let value = |n, age| {
        json!({"status":"collecting","value":n,"raw":n,
            "age_ms":age,"stale_after_ms":6000,"polls":poll,"sampled_ms":null})
    };
    json!({"version":1,"simulated":false,"source":"direct","clock_available":false,
        "now_ms":0,"indices":{"poa":90,"pmv":1},"sensors":{
            "pm25":value(13,pm_age),"co2":value(750,0),"temperature":value(24,0),
            "humidity":value(53,0),"tvoc":{"status":"preparing","remaining_ms":352000}
    }})
}

#[test]
fn a_new_clock_notice_does_not_require_a_new_sensor_poll() {
    let t = Instant::now();
    let mut frame = state(1, 0);
    frame["time_sync"] = json!("unavailable");
    let mut live = live(frame.clone(), t);
    assert!(live.apply(t, true));
    frame["time_sync_error"] = json!("retry_wait");
    assert!(receive(&mut live, frame, t + MS(100), false));
    assert!(live.apply(t + MS(100), true));
}

#[test]
fn a_new_particle_run_has_its_own_lifetime_even_with_the_same_poll_count() {
    let t = Instant::now();
    let mut old = state(1, 5800);
    old["sensors"]["pm25"]["pm25_run"] = json!(1);
    let mut live = live(old, t);
    assert!(live.apply(t, true));
    let mut new = state(1, 0);
    new["sensors"]["pm25"]["pm25_run"] = json!(2);
    new["sensors"]["pm25"]["value"] = json!(0);
    assert!(receive(&mut live, new, t + MS(100), false));
    assert!(live.apply(t + MS(100), false));
    assert!(!live.apply(t + MS(200), true));
    assert_eq!(live.snapshot.sensors.pm25.value, Some(0.));
    assert!(live.apply(t + MS(6100), true));
    assert_eq!(live.snapshot.sensors.pm25.status, Some(Status::Stale));
}

#[test]
fn held_touch_coalesces_until_the_displayed_sample_expires() {
    let t = Instant::now();
    let mut live = live(state(1, 0), t);
    assert!(live.apply(t, true));
    for n in 2..=3 {
        let at = t + MS((n - 1) * 2000);
        assert!(receive(&mut live, state(n, 0), at, false));
        assert!(!live.apply(at, false));
    }
    assert!(live.pending);
    assert!(!live.apply(t + MS(5999), false));
    assert!(live.apply(t + MS(6000), false));
    assert_eq!(live.snapshot.sensors.co2.polls, Some(3));
    assert_eq!(live.snapshot.sensors.co2.value, Some(750.));
    assert_eq!(live.deadline, Some(t + MS(10000)));
    assert!(!live.apply(t + MS(6001), false));
}

#[test]
fn no_reply_expires_only_the_old_uart_frame_and_does_not_change_polls() {
    let t = Instant::now();
    let mut live = live(state(18, 5800), t);
    assert!(live.apply(t, true));
    assert!(!live.apply(t + MS(199), true));
    assert!(live.apply(t + MS(200), false));
    let s = &live.snapshot.sensors;
    assert_eq!(s.co2.polls, Some(18));
    assert_eq!(s.co2.value, Some(750.));
    assert_eq!(s.pm25.status, Some(Status::Stale));
    assert!(s.pm25.value.is_none() && s.pm25.raw.is_none());
    assert_eq!(s.tvoc.remaining_ms, Some(352000));
    assert_eq!(live.deadline, Some(t + MS(6000)));
    assert!(!live.apply(t + MS(201), true));
    assert_eq!(decode_state(&live.snapshot)[0].value, None);
}

#[test]
fn repeated_payload_cannot_revive_a_stale_sample_but_a_new_poll_can() {
    let t = Instant::now();
    let mut live = live(state(5, 5900), t);
    assert!(live.apply(t, true));
    receive(&mut live, state(5, 5900), t + MS(70), false);
    assert!(live.apply(t + MS(100), false));
    assert!(!receive(&mut live, state(5, 5900), t + MS(200), false));
    assert!(!live.apply(t + MS(201), true));
    assert_eq!(live.snapshot.sensors.pm25.status, Some(Status::Stale));
    assert!(receive(&mut live, state(6, 80), t + MS(250), false));
    assert!(live.apply(t + MS(250), false));
    assert_eq!(live.snapshot.sensors.pm25.value, Some(13.));
}

#[test]
fn older_report_shortens_the_deadline_and_failed_poll_does_not_extend_it() {
    let t = Instant::now();
    let mut frame = state(1, 200);
    frame["sensors"]["pm25"]["sampled_ms"] = 20_000.into();
    let mut live = live(frame.clone(), t);
    assert!(live.apply(t, true));
    frame["sensors"]["pm25"]["age_ms"] = 5700.into();
    receive(&mut live, frame.clone(), t + MS(100), false);
    frame["sensors"]["pm25"]["polls"] = 2.into();
    frame["sensors"]["pm25"]["error"] = "checksum".into();
    receive(&mut live, frame.clone(), t + MS(200), false);
    assert!(!live.apply(t + MS(399), false));
    assert!(live.apply(t + MS(400), false));
    assert_eq!(live.snapshot.sensors.pm25.status, Some(Status::Stale));
    frame["sensors"]["pm25"]["polls"] = 3.into();
    frame["sensors"]["pm25"]["sampled_ms"] = 26_000.into();
    frame["sensors"]["pm25"]["age_ms"] = 0.into();
    frame["sensors"]["pm25"]["error"] = Value::Null;
    receive(&mut live, frame, t + MS(500), false);
    assert!(live.apply(t + MS(500), false));
    assert_eq!(live.snapshot.sensors.pm25.status, Some(Status::Collecting));
}

#[test]
fn unknown_age_is_not_current_and_inactive_channels_keep_their_status() {
    let t = Instant::now();
    let mut frame = state(1, 0);
    frame["sensors"]["co2"]["age_ms"] = Value::Null;
    frame["sensors"]["pm25"] = json!({"status":"disabled"});
    frame["sensors"]["tvoc"] = json!({"status":"initializing","remaining_ms":12000000});
    let mut live = live(frame, t);
    assert!(live.apply(t, true));
    assert_eq!(live.snapshot.sensors.co2.status, Some(Status::Stale));
    assert!(live.apply(t + MS(6000), false));
    assert_eq!(live.snapshot.sensors.pm25.status, Some(Status::Disabled));
    assert_eq!(
        live.snapshot.sensors.tvoc.status,
        Some(Status::Initializing)
    );
    assert_eq!(live.deadline, None);
}

#[test]
fn expiry_preserves_the_saved_chart_and_cursor() {
    let t = Instant::now();
    let mut sample = state(1, 0);
    sample["clock_available"] = true.into();
    sample["now_ms"] = 90_000_000.into();
    let mut live = live(sample, t);
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    assert!(live.apply(t, true));
    ui.app.observe_state(&live.snapshot);
    ui.app.open_history(crate::history::Window::Day);
    ui.app
        .set_history(&json!({"window":"24h","now_ms":90000000,"end_ms":90000000,
            "simulated":false,"step_ms":900000,"sensors":{"co2":vec![600.;96]}}))
        .unwrap();
    ui.render(&mut frame).unwrap();
    let cursor = ui.app.history.cursor;
    let before = frame.clone();
    assert!(live.apply(t + MS(6000), false));
    ui.app.observe_state(&live.snapshot);
    assert_eq!(ui.app.history_request(), None);
    assert_eq!(ui.app.history.cursor, cursor);
    ui.render(&mut frame).unwrap();
    assert!(frame == before);
}

#[test]
fn expiry_refreshes_the_saver_without_waking_a_dark_screen() {
    use crate::screen::Mode;
    let t = Instant::now();
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    for mode in [Mode::Saver, Mode::Off] {
        let mut live = live(state(1, 0), t);
        assert!(live.apply(t, true));
        ui.app.screen.mode = mode;
        ui.app.screen.prefs.saver = 1;
        ui.app.observe_state(&live.snapshot);
        if mode == Mode::Saver {
            ui.render(&mut frame).unwrap();
        }
        assert!(!ui.egui.sample_needs_frame(&ui.app));
        assert!(live.apply(t + MS(6000), false));
        ui.app.observe_state(&live.snapshot);
        assert_eq!(ui.app.screen.mode, mode);
        assert_eq!(ui.egui.sample_needs_frame(&ui.app), mode == Mode::Saver);
    }
}

#[test]
fn status_change_clears_a_cached_card_and_its_index_during_a_hold() {
    let t = Instant::now();
    let mut live = live(state(4, 0), t);
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    assert!(live.apply(t, true));
    ui.app.observe_state(&live.snapshot);
    ui.render(&mut frame).unwrap();
    let prior = frame.clone();
    ui.app
        .input(crate::touch::Pointer::button(350., 410., true));
    assert!(ui.app.touching());
    let mut lost = state(4, 300);
    lost["sensors"]["co2"] = json!({"status":"stale","polls":4});
    assert!(receive(&mut live, lost.clone(), t + MS(300), false));
    assert!(live.apply(t + MS(300), false));
    ui.app.observe_state(&live.snapshot);
    ui.render(&mut frame).unwrap();
    assert!(frame != prior);
    assert!(ui.app.touching());
    lost["indices"]["poa"] = Value::Null;
    ui.app.observe(&lost).unwrap();
    let mut expected = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut expected).unwrap();
    assert!(frame == expected);
}
