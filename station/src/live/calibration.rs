//! Owner requests that write to the S8: background calibration to 400 ppm
//! and the ABC period. Only the CO2 runner owns the port, so every write
//! happens there, between two polls. Nothing is written without a request
//! saved by the panel after this station started.
use crate::sensors::{s8, uart};
use serde::Serialize;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// The owner leaves the device in fresh air before the write, as after the
/// stock CO2Runner::restoreSensor confirmation (240 s).
pub(super) const SETTLE: Duration = Duration::from_secs(240);
/// The S8 needs at least one 2 s measurement period to apply the command.
/// The stock firmware pauses 6 s before it reads HR1.
pub(super) const APPLY: Duration = Duration::from_secs(6);
/// A raw reading above this is not fresh air. Calibrating there would pull
/// every later reading down by the difference.
pub(super) const FRESH_MAX_PPM: u16 = 1000;
/// The last reading must be this recent when the command is sent.
const READING_MAX_AGE: Duration = Duration::from_secs(10);

/// What the committed display profile asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Request {
    /// The run number of a requested calibration, like `pm25_run`.
    pub calibrate: Option<u64>,
    /// None keeps whatever the sensor has.
    pub abc: Option<bool>,
}

pub(super) fn request(snapshot: Option<&[u8]>) -> Request {
    #[derive(serde::Deserialize)]
    struct Fields {
        version: u8,
        #[serde(default)]
        co2_calibrate: bool,
        #[serde(default)]
        co2_calibration_run: u64,
        #[serde(default)]
        co2_abc: Option<bool>,
    }
    let Some(f) = snapshot.and_then(|s| serde_json::from_slice::<Fields>(s).ok()) else {
        return Request::default();
    };
    if f.version != 1 {
        return Request::default();
    }
    Request {
        calibrate: f.co2_calibrate.then_some(f.co2_calibration_run),
        abc: f.co2_abc,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Idle,
    /// Waiting for the device to settle in fresh air.
    Waiting,
    /// The command was accepted, HR1 is checked after [`APPLY`].
    Applying,
    Finished,
    Failed,
}

/// Published as `co2_service` in /v1/state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub phase: Phase,
    /// The run this phase belongs to.
    pub run: Option<u64>,
    pub remaining_ms: u64,
    pub error: Option<&'static str>,
    /// HR32 as last read. None: not read yet or not supported.
    pub abc_hours: Option<u16>,
    pub abc_error: Option<&'static str>,
}

/// Shared between the station loop, which sets the request, and the runner.
#[derive(Default)]
pub(super) struct Control {
    request: Mutex<Option<Request>>,
    report: Mutex<Report>,
}

impl Control {
    pub(super) fn new() -> Arc<Self> {
        Arc::default()
    }

    pub(super) fn set_request(&self, request: Request) {
        *self.request.lock().unwrap() = Some(request);
    }

    pub(super) fn report(&self) -> Report {
        *self.report.lock().unwrap()
    }
}

/// The S8 operations the service needs. The runner passes its port.
pub(super) trait Bus {
    fn write(&mut self, register: u16, value: u16) -> Result<(), uart::Error>;
    fn read(&mut self, register: u16) -> Result<u16, uart::Error>;
}

impl Bus for uart::Co2 {
    fn write(&mut self, register: u16, value: u16) -> Result<(), uart::Error> {
        self.write_register(register, value)
    }
    fn read(&mut self, register: u16) -> Result<u16, uart::Error> {
        self.read_register(register)
    }
}

fn reason(e: &uart::Error) -> &'static str {
    match e {
        uart::Error::Protocol(s8::Error::Exception(_)) => "rejected",
        uart::Error::Port(e) if e.kind() == std::io::ErrorKind::TimedOut => "timeout",
        _ => "sensor_write",
    }
}

#[derive(Default)]
pub(super) struct Service {
    /// The calibration run already handled. The first request seen is
    /// adopted without a write: a request saved before this station
    /// started is never replayed.
    handled: Option<Option<u64>>,
    due: Option<(u64, Instant)>,
    verify: Option<(u64, Instant)>,
    /// ABC: HR32 read once at start, one write per requested value.
    abc_read: bool,
    abc_tried: Option<bool>,
    last: Option<(Instant, u16)>,
    report: Report,
}

impl Service {
    /// Remember the latest valid raw reading for the fresh-air check.
    pub(super) fn observe(&mut self, at: Instant, reading: &Result<s8::Reading, uart::Error>) {
        if let Ok(r) = reading {
            self.last = Some((at, r.raw_ppm));
        }
    }

    /// Run due operations before the next poll. Returns the new report.
    pub(super) fn step(&mut self, bus: &mut impl Bus, request: Request, now: Instant) -> Report {
        if !self.abc_read {
            self.abc_read = true;
            self.read_abc(bus);
        }
        self.abc(bus, request.abc);
        self.calibration(bus, request.calibrate, now);
        self.report
    }

    fn read_abc(&mut self, bus: &mut impl Bus) {
        match bus.read(s8::ABC_PERIOD) {
            Ok(hours) => {
                self.report.abc_hours = Some(hours);
                self.report.abc_error = None;
            }
            Err(e) => {
                self.report.abc_hours = None;
                self.report.abc_error = Some(reason(&e));
            }
        }
    }

    fn abc(&mut self, bus: &mut impl Bus, wanted: Option<bool>) {
        let (Some(wanted), Some(hours)) = (wanted, self.report.abc_hours) else {
            return;
        };
        // HR32 lives in EEPROM. Write only on a real difference, once.
        if (hours != 0) == wanted || self.abc_tried == Some(wanted) {
            return;
        }
        self.abc_tried = Some(wanted);
        let value = if wanted { s8::ABC_HOURS } else { 0 };
        if let Err(e) = bus.write(s8::ABC_PERIOD, value) {
            eprintln!("S8 ABC write failed: {e:?}");
            self.report.abc_error = Some(reason(&e));
            return;
        }
        self.read_abc(bus);
        eprintln!(
            "S8 ABC period set to {value} h, read back {:?}",
            self.report.abc_hours
        );
    }

    fn calibration(&mut self, bus: &mut impl Bus, wanted: Option<u64>, now: Instant) {
        if self.handled.is_none() {
            // Report the adopted run as idle, so the panel stops waiting.
            self.handled = Some(wanted);
            self.report.run = wanted;
        }
        let handled = self.handled.flatten();
        let left = |end: Instant| end.saturating_duration_since(now).as_millis() as u64;
        if let Some((run, at)) = self.verify {
            self.report.remaining_ms = left(at);
            if now < at {
                return;
            }
            self.verify = None;
            self.handled = Some(Some(run));
            match bus.read(s8::ACK) {
                Ok(ack) if ack & s8::BACKGROUND_DONE != 0 => self.finish(run, None),
                Ok(_) => self.finish(run, Some("not_confirmed")),
                Err(e) => self.finish(run, Some(reason(&e))),
            }
            return;
        }
        let Some(run) = wanted.filter(|&run| Some(run) != handled) else {
            // Withdrawn while waiting: nothing was written.
            if self.due.take().is_some() {
                self.report.phase = Phase::Idle;
                self.report.run = None;
                self.report.remaining_ms = 0;
            }
            return;
        };
        let apply_ms = APPLY.as_millis() as u64;
        let due = match self.due {
            Some((due_run, at)) if due_run == run => at,
            _ => {
                self.due = Some((run, now + SETTLE));
                self.report = Report {
                    phase: Phase::Waiting,
                    run: Some(run),
                    remaining_ms: (SETTLE + APPLY).as_millis() as u64,
                    error: None,
                    ..self.report
                };
                return;
            }
        };
        self.report.remaining_ms = left(due) + apply_ms;
        if now < due {
            return;
        }
        self.due = None;
        self.handled = Some(Some(run));
        let fresh = match self.last {
            Some((seen, ppm)) if now.saturating_duration_since(seen) <= READING_MAX_AGE => {
                ppm <= FRESH_MAX_PPM
            }
            _ => return self.finish(run, Some("no_reading")),
        };
        if !fresh {
            return self.finish(run, Some("not_fresh_air"));
        }
        // HR1 first, so a stale acknowledgement cannot confirm this run.
        let sent = bus
            .write(s8::ACK, 0)
            .and_then(|_| bus.write(s8::COMMAND, s8::BACKGROUND_CALIBRATION));
        match sent {
            Ok(()) => {
                eprintln!("S8 background calibration sent, run {run}");
                self.verify = Some((run, now + APPLY));
                self.report.phase = Phase::Applying;
                self.report.remaining_ms = apply_ms;
            }
            Err(e) => self.finish(run, Some(reason(&e))),
        }
    }

    fn finish(&mut self, run: u64, error: Option<&'static str>) {
        match error {
            None => eprintln!("S8 background calibration confirmed, run {run}"),
            Some(e) => eprintln!("S8 background calibration failed, run {run}: {e}"),
        }
        self.report.phase = if error.is_some() {
            Phase::Failed
        } else {
            Phase::Finished
        };
        self.report.run = Some(run);
        self.report.remaining_ms = 0;
        self.report.error = error;
    }
}

/// The runner's part: one step with the current request, then publish.
pub(super) fn step(service: &mut Service, control: &Control, bus: &mut impl Bus, now: Instant) {
    // No profile has been read yet: wait, so the first request is adopted.
    let Some(request) = *control.request.lock().unwrap() else {
        return;
    };
    let report = service.step(bus, request, now);
    *control.report.lock().unwrap() = report;
}

#[cfg(test)]
mod tests;
