use super::*;
use std::io;

/// Records every operation. Reads return the register values below.
#[derive(Default)]
struct Fake {
    log: Vec<(char, u16, u16)>,
    abc: Option<u16>,
    ack: u16,
    fail_writes: bool,
}

impl Bus for Fake {
    fn write(&mut self, register: u16, value: u16) -> Result<(), uart::Error> {
        self.log.push(('w', register, value));
        if self.fail_writes {
            return Err(uart::Error::Port(io::ErrorKind::TimedOut.into()));
        }
        match register {
            s8::ABC_PERIOD => self.abc = Some(value),
            s8::ACK => self.ack = value,
            s8::COMMAND => self.ack |= s8::BACKGROUND_DONE,
            _ => (),
        }
        Ok(())
    }

    fn read(&mut self, register: u16) -> Result<u16, uart::Error> {
        self.log.push(('r', register, 0));
        match register {
            s8::ABC_PERIOD => self
                .abc
                .ok_or(uart::Error::Protocol(s8::Error::Exception(2))),
            s8::ACK => Ok(self.ack),
            _ => unreachable!(),
        }
    }
}

fn reading(ppm: u16) -> Result<s8::Reading, uart::Error> {
    Ok(s8::Reading {
        raw_ppm: ppm,
        ppm: ppm.into(),
    })
}

fn calibrate(run: u64) -> Request {
    Request {
        calibrate: Some(run),
        abc: None,
    }
}

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn profile_fields_and_defaults() {
    let parse = |s: &str| request(Some(s.as_bytes()));
    assert_eq!(request(None), Request::default());
    assert_eq!(parse(r#"{"version":1}"#), Request::default());
    assert_eq!(
        parse(r#"{"version":1,"co2_calibrate":true,"co2_calibration_run":4,"co2_abc":false}"#),
        Request {
            calibrate: Some(4),
            abc: Some(false)
        }
    );
    assert_eq!(
        parse(r#"{"version":1,"co2_calibrate":false,"co2_calibration_run":4}"#),
        Request::default()
    );
    assert_eq!(
        parse(r#"{"version":2,"co2_calibrate":true,"co2_abc":true}"#),
        Request::default()
    );
    assert_eq!(parse("{"), Request::default());
}

#[test]
fn a_request_present_at_start_is_never_replayed() {
    let mut bus = Fake {
        abc: Some(180),
        ..Fake::default()
    };
    let mut s = Service::default();
    let t = Instant::now();
    s.observe(t, &reading(420));
    for i in 0..200 {
        s.step(&mut bus, calibrate(7), t + SECOND * i * 2);
    }
    assert_eq!(bus.log, [('r', s8::ABC_PERIOD, 0)]);
    assert_eq!((s.report.phase, s.report.run), (Phase::Idle, Some(7)));
    assert_eq!(s.report.abc_hours, Some(180));
}

#[test]
fn calibration_waits_then_clears_commands_and_confirms() {
    let mut bus = Fake {
        abc: Some(180),
        ack: s8::BACKGROUND_DONE,
        ..Fake::default()
    };
    let mut s = Service::default();
    let t = Instant::now();
    s.step(&mut bus, Request::default(), t);
    let r = s.step(&mut bus, calibrate(1), t);
    assert_eq!(
        (r.phase, r.run, r.remaining_ms),
        (Phase::Waiting, Some(1), 246_000)
    );
    let before = t + SETTLE - SECOND;
    s.observe(before, &reading(430));
    let r = s.step(&mut bus, calibrate(1), before);
    assert_eq!((r.phase, r.remaining_ms), (Phase::Waiting, 7_000));
    assert_eq!(bus.log.len(), 1, "nothing written while settling");
    let r = s.step(&mut bus, calibrate(1), t + SETTLE);
    assert_eq!(r.phase, Phase::Applying);
    // The stale acknowledgement is cleared before the command.
    assert_eq!(
        bus.log[1..],
        [
            ('w', s8::ACK, 0),
            ('w', s8::COMMAND, s8::BACKGROUND_CALIBRATION)
        ]
    );
    let r = s.step(&mut bus, calibrate(1), t + SETTLE + SECOND * 2);
    assert_eq!((r.phase, r.remaining_ms), (Phase::Applying, 4_000));
    let r = s.step(&mut bus, calibrate(1), t + SETTLE + APPLY);
    assert_eq!((r.phase, r.run, r.error), (Phase::Finished, Some(1), None));
    assert_eq!(bus.log.last(), Some(&('r', s8::ACK, 0)));
    let writes = bus.log.len();
    for i in 0..10 {
        s.step(&mut bus, calibrate(1), t + SETTLE * 2 + SECOND * i);
    }
    assert_eq!(bus.log.len(), writes, "a finished run is done");
}

#[test]
fn missing_acknowledgement_fails_the_run() {
    struct Deaf(Fake);
    impl Bus for Deaf {
        fn write(&mut self, register: u16, value: u16) -> Result<(), uart::Error> {
            self.0.log.push(('w', register, value));
            Ok(())
        }
        fn read(&mut self, register: u16) -> Result<u16, uart::Error> {
            self.0.read(register)
        }
    }
    let mut bus = Deaf(Fake::default());
    let mut s = Service::default();
    let t = Instant::now();
    s.step(&mut bus, Request::default(), t);
    s.step(&mut bus, calibrate(2), t);
    s.observe(t + SETTLE, &reading(410));
    s.step(&mut bus, calibrate(2), t + SETTLE);
    let r = s.step(&mut bus, calibrate(2), t + SETTLE + APPLY);
    assert_eq!((r.phase, r.error), (Phase::Failed, Some("not_confirmed")));
    // HR32 was unreadable: the ABC state is unknown.
    assert_eq!((r.abc_hours, r.abc_error), (None, Some("rejected")));
}

#[test]
fn stale_or_high_readings_refuse_the_write() {
    for (seen, ppm, error) in [
        (SECOND * 11, 420, "no_reading"),
        (SECOND, 1001, "not_fresh_air"),
    ] {
        let mut bus = Fake::default();
        let mut s = Service::default();
        let t = Instant::now();
        s.step(&mut bus, Request::default(), t);
        s.step(&mut bus, calibrate(3), t);
        s.observe(t + SETTLE - seen, &reading(ppm));
        s.observe(
            t + SETTLE - seen,
            &Err(uart::Error::Protocol(s8::Error::Frame)),
        );
        let r = s.step(&mut bus, calibrate(3), t + SETTLE);
        assert_eq!((r.phase, r.error), (Phase::Failed, Some(error)));
        assert!(bus.log.iter().all(|op| op.0 == 'r'), "{:?}", bus.log);
    }
}

#[test]
fn withdrawn_or_replaced_requests_restart_the_wait() {
    let mut bus = Fake::default();
    let mut s = Service::default();
    let t = Instant::now();
    s.step(&mut bus, Request::default(), t);
    s.step(&mut bus, calibrate(1), t);
    let r = s.step(&mut bus, Request::default(), t + SETTLE / 2);
    assert_eq!((r.phase, r.run), (Phase::Idle, None));
    let r = s.step(&mut bus, calibrate(2), t + SETTLE / 2);
    assert_eq!((r.phase, r.run), (Phase::Waiting, Some(2)));
    s.observe(t + SETTLE, &reading(400));
    let r = s.step(&mut bus, calibrate(2), t + SETTLE);
    assert_eq!(r.phase, Phase::Waiting, "the wait restarted");
    assert!(bus.log.iter().all(|op| op.0 == 'r'));
}

#[test]
fn write_errors_fail_without_retrying() {
    let mut bus = Fake {
        fail_writes: true,
        abc: Some(180),
        ..Fake::default()
    };
    let mut s = Service::default();
    let t = Instant::now();
    s.step(&mut bus, Request::default(), t);
    s.step(&mut bus, calibrate(1), t);
    s.observe(t + SETTLE, &reading(400));
    let r = s.step(&mut bus, calibrate(1), t + SETTLE);
    assert_eq!((r.phase, r.error), (Phase::Failed, Some("timeout")));
    let off = Request {
        calibrate: Some(1),
        abc: Some(false),
    };
    for i in 0..5 {
        s.step(&mut bus, off, t + SETTLE + SECOND * i);
    }
    let writes: Vec<_> = bus.log.iter().filter(|op| op.0 == 'w').collect();
    assert_eq!(
        writes,
        [&('w', s8::ACK, 0), &('w', s8::ABC_PERIOD, 0)],
        "one attempt each"
    );
    assert_eq!(s.report.abc_error, Some("timeout"));
}

#[test]
fn abc_is_written_only_when_the_choice_differs() {
    let mut bus = Fake {
        abc: Some(180),
        ..Fake::default()
    };
    let mut s = Service::default();
    let t = Instant::now();
    let abc = |abc| Request {
        calibrate: None,
        abc,
    };
    s.step(&mut bus, abc(None), t);
    s.step(&mut bus, abc(Some(true)), t);
    assert_eq!(bus.log, [('r', s8::ABC_PERIOD, 0)]);
    let r = s.step(&mut bus, abc(Some(false)), t);
    assert_eq!(r.abc_hours, Some(0));
    assert_eq!(
        bus.log[1..],
        [('w', s8::ABC_PERIOD, 0), ('r', s8::ABC_PERIOD, 0)]
    );
    for _ in 0..3 {
        s.step(&mut bus, abc(Some(false)), t);
    }
    let r = s.step(&mut bus, abc(Some(true)), t);
    assert_eq!(r.abc_hours, Some(s8::ABC_HOURS));
    assert_eq!(bus.log.len(), 5);
}

#[test]
fn the_runner_waits_for_the_first_profile() {
    let control = Control::new();
    let mut bus = Fake::default();
    let mut s = Service::default();
    step(&mut s, &control, &mut bus, Instant::now());
    assert!(bus.log.is_empty());
    control.set_request(calibrate(9));
    step(&mut s, &control, &mut bus, Instant::now());
    assert_eq!(control.report().unwrap().phase, Phase::Idle);
    assert_eq!(bus.log, [('r', s8::ABC_PERIOD, 0)]);
}
