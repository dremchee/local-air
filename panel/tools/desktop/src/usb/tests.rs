use super::*;
use air_display::{Preview, KEYS};

#[test]
#[ignore = "needs a CGS1 on USB with archived CO2 readings"]
fn usb_month_has_display_counts() -> Result<()> {
    let data = get("v1/history/display/30d")?;
    assert!(data["band_counts"]["co2"].is_array());
    assert!(data["daily_averages"]["temperature"].is_array());
    for i in 0..30 {
        let counts = data["band_counts"]["co2"][i].as_array().unwrap();
        let total: u64 = counts.iter().map(|n| n.as_u64().unwrap()).sum();
        assert_eq!(total > 0, !data["sensors"]["co2"][i].is_null());
    }
    Ok(())
}

#[test]
#[ignore = "needs a CGS1 on USB"]
fn usb_wifi_reads_the_supplicant_lists() -> Result<()> {
    let list = networks()?;
    assert!(list.iter().any(|n| n.connected || n.saved || n.signal > 0));
    for n in &list {
        println!(
            "{} connected={} saved={} away={}",
            n.ssid, n.connected, n.saved, n.away
        );
    }
    Ok(())
}
use air_display::{nav::Page, SIDE};
use serde_json::json;

fn sh(script: &str, within: u64) -> io::Result<Output> {
    let mut command = Command::new("/bin/sh");
    let within = Duration::from_millis(within);
    output(command.args(["-c", script]), within, 1 << 20)
}

#[test]
fn a_program_that_hangs_is_stopped() {
    let began = Instant::now();
    // The second one leaves a process that keeps the pipes open.
    for script in ["exec sleep 20", "sleep 5 & sleep 5", "sleep 5 & exit 0"] {
        let failed = sh(script, 200).err().map(|e| e.kind());
        assert_eq!(failed, Some(io::ErrorKind::TimedOut), "{script}");
    }
    assert!(began.elapsed() < Duration::from_secs(4));
}

#[test]
fn a_long_reply_and_the_reason_of_a_failure_arrive() {
    let done = sh("head -c 300000 /dev/zero; echo no device >&2; exit 1", 9000).unwrap();
    assert!(!done.ok);
    assert_eq!(done.out.len(), 300_000);
    assert_eq!(done.err, b"no device\n");
    assert!(sh("true", 9000).unwrap().ok);
}

fn sample(seq: u64, co2: u32) -> Value {
    let mut frame = json!({"version":1,"simulated":false,"source":"direct",
        "now_ms":90_000_000 + seq * 2000, "history_display":true,"clock_available":true,
        "sensors":{}});
    for key in KEYS {
        frame["sensors"][key] = json!({"status":"disabled"});
    }
    frame["sensors"]["co2"] = json!({"status":"collecting","polls":seq,"value":co2,
        "age_ms":500,"stale_after_ms":6000});
    frame
}

#[test]
fn rejects_simulated_incomplete_and_unexpected_api_requests() {
    let mut packet = sample(1, 770);
    validate(&packet).unwrap();
    packet["simulated"] = true.into();
    assert!(validate(&packet).is_err());
    packet["simulated"] = false.into();
    packet["sensors"]["humidity"] = Value::Null;
    assert!(validate(&packet).is_err());
    assert!(get("health").is_err());
    assert!(get("v1/history/display/24h'").is_err());
}

#[test]
fn waiting_screen_replaces_stale_readings_until_reconnected() -> Result<()> {
    use crate::{kit::Waiting, Demo, Source};
    let mut demo = Demo::usb()?;
    let now = Instant::now();
    assert_eq!(demo.waiting(), Some(Waiting::Connecting));
    demo.render()?;
    let first = demo.pixels.clone();
    demo.ui.app.tick_ui(std::time::Duration::from_millis(300));
    demo.render()?;
    let end = 322 * air_display::SIDE;
    assert!(first[..end] != demo.pixels[..end]);
    assert!(first[end..] == demo.pixels[end..]);
    let receive = |demo: &mut Demo, packet, time| {
        let Source::Usb(usb) = &mut demo.source else {
            unreachable!()
        };
        usb.receive(&demo.ui.app, packet, time);
        usb.apply(&mut demo.ui.app, time);
    };
    receive(&mut demo, None, now);
    assert_eq!(demo.waiting(), Some(Waiting::Disconnected));
    demo.render()?;
    let offline = demo.pixels.clone();
    let mut watch = crate::monitor::Watch::default();
    watch.monitor.facts.push(("Model", "CGS1".into()));
    demo.monitor = Some(watch);
    assert_eq!(demo.waiting(), Some(Waiting::Readings));
    demo.render()?;
    assert!(demo.pixels != offline);
    demo.monitor = None;
    for seq in 1..=2 {
        receive(
            &mut demo,
            Some(validate(&sample(seq, 740))?),
            now + PERIOD * (2 * seq as u32),
        );
        assert_eq!(demo.waiting(), None);
        demo.render()?;
        assert!(demo.pixels != offline);
        receive(&mut demo, None, now + PERIOD * (2 * seq as u32 + 1));
        demo.render()?;
        assert!(demo.pixels == offline);
    }
    Ok(())
}

#[test]
fn live_redraw_expiry_and_reconnect_preserve_navigation() -> Result<()> {
    let mut ui = Preview::new()?;
    ui.app.sync_display_time(None);
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels)?;
    let mut usb = Connection::new();
    let now = Instant::now();
    usb.receive(&ui.app, Some(validate(&sample(1, 770))?), now);
    assert!(usb.apply(&mut ui.app, now));
    ui.render(&mut pixels)?;
    let before = pixels.clone();
    usb.receive(&ui.app, Some(validate(&sample(2, 1200))?), now + PERIOD);
    assert_eq!(usb.sequence("co2"), None);
    assert!(usb.apply(&mut ui.app, now + PERIOD));
    assert_eq!(usb.sequence("co2"), Some(2));
    assert_eq!(usb.sequence("temperature"), None);
    ui.render(&mut pixels)?;
    assert!(before != pixels);
    let fresh = pixels.clone();
    usb.receive(&ui.app, None, now + PERIOD * 2);
    assert_eq!(usb.link, Link::Offline);
    assert!(!usb.apply(&mut ui.app, now + Duration::from_millis(7499)));
    assert!(usb.apply(&mut ui.app, now + Duration::from_millis(7500)));
    ui.render(&mut pixels)?;
    assert!(fresh != pixels);
    assert_eq!(usb.sequence("co2"), None);
    assert_eq!(
        usb.live.as_ref().unwrap().snapshot.sensors.co2.status,
        Some(Status::Stale)
    );
    ui.app.navigation.page = Page::Quick;
    usb.receive(&ui.app, Some(validate(&sample(3, 780))?), now + PERIOD * 4);
    assert!(usb.apply(&mut ui.app, now + PERIOD * 4));
    assert_eq!(usb.link, Link::Online);
    assert_eq!(ui.app.navigation.page, Page::Quick);
    assert_eq!(usb.sequence("co2"), Some(3));
    Ok(())
}
