//! Freeze one display profile and publish a coherent collector cycle.
use super::{now_ms, runner, session::RunSession, soft_storage, Recorder};
use crate::{
    history::archive::{Archive, Values},
    live::{
        calibration,
        clock::{Clock, Recovery, Stamp, SyncReport},
        particles, profile, voc, Feed, Result,
    },
};
use std::{path::Path, sync::Arc, time::Instant};

pub(super) struct Publisher {
    clock: Clock,
    recovery: Option<Recovery<'static>>,
    display: Option<(&'static Path, u32)>,
    dev: bool,
    calibration_supported: bool,
    co2_control: Arc<calibration::Control>,
    tvoc_resets: voc::ResetRuns,
}

pub(super) struct Published {
    pub stamp: Stamp,
    pub observed: Instant,
    pub values: Values,
    pub boundary: bool,
}

impl Publisher {
    pub fn new(
        clock: Clock,
        dev: bool,
        appliance_child: bool,
        calibration_supported: bool,
        archive: &Archive,
    ) -> Result<Self> {
        Ok(Self {
            clock,
            recovery: None,
            display: appliance_child.then_some((Path::new(profile::DISPLAY), 0)),
            dev,
            calibration_supported,
            co2_control: calibration::Control::new(),
            tvoc_resets: voc::ResetRuns::load(archive)?,
        })
    }

    pub fn calibration_control(&self) -> Arc<calibration::Control> {
        self.co2_control.clone()
    }

    pub fn start_recovery(&mut self, archive: &Archive) {
        self.recovery = Recovery::start(&self.clock, archive);
    }

    pub fn publish(
        &mut self,
        feed: &Feed,
        air: &mut runner::Station<'_>,
        archive: &mut Archive,
        pm: &mut particles::Worker,
        session: &RunSession,
    ) -> Result<Published> {
        let observed = Instant::now();
        let tick = observed.duration_since(self.clock.origin).as_millis() as u64;
        let mut pm_request = None;
        let mut tvoc_reset = None;
        let stamp = air.recorder.begin_observation(self.display, |snapshot| {
            // Only the appliance reads the panel's profile. Development
            // runs never issue calibration commands.
            if self.display.is_some() {
                if self.calibration_supported {
                    self.co2_control.set_request(calibration::request(snapshot));
                }
                tvoc_reset = voc::reset_request(snapshot);
            }
            pm_request = if self.dev {
                particles::settings()
            } else {
                particles::requested(snapshot)
            };
            match &mut self.recovery {
                Some(panel) => panel.sample(&mut self.clock, archive, snapshot, || {
                    session.stop_requested()
                }),
                None => self.clock.sample(archive, tick, now_ms().ok()),
            }
        });
        let (particle, pm_value) = pm.for_cycle(tick, stamp, pm_request)?;
        if self.display.is_some() {
            feed.set_co2_service(self.co2_control.report());
            // A failed reset stays requested and is tried on a later cycle.
            let reset = self.tvoc_resets.take(archive, tvoc_reset);
            if soft_storage(reset, "TVOC reset")? == Some(true) {
                air_journal::report!("TVOC reset requested by the owner");
                air.reset_tvoc();
            }
            feed.set_tvoc_reset_run(self.tvoc_resets.applied());
        }
        let (values, boundary) = publish_cycle(
            feed,
            &mut air.recorder,
            archive,
            Cycled {
                stamp,
                observed,
                particle,
                pm_value,
                time_sync: self.recovery.as_ref().map(Recovery::sync_report),
            },
        )?;
        Ok(Published {
            stamp,
            observed,
            values,
            boundary,
        })
    }
}

/// What AirRunner knows at the start of one cycle.
pub(super) struct Cycled {
    pub stamp: Stamp,
    pub observed: Instant,
    pub particle: crate::model::Reading,
    pub pm_value: Option<f32>,
    pub time_sync: Option<SyncReport>,
}

/// Publish one AirRunner cycle and write history from the values the sensor
/// runners have already delivered: AirDataController::onFifteenMinutesUpdated
/// takes what each one last measured, never a sample from after `observed`.
/// Returns those values and whether a quarter boundary was written.
pub(super) fn publish_cycle(
    feed: &Feed,
    recorder: &mut Recorder,
    archive: &mut Archive,
    c: Cycled,
) -> Result<(Values, bool)> {
    feed.tick(c.stamp, c.particle, c.observed, c.time_sync);
    let values = feed.values_at(c.observed);
    let boundary = soft_storage(
        recorder.store_station(archive, c.stamp, values, c.pm_value),
        "history write",
    )?;
    // A failing archive will not deliver the quarter soon: show the gap.
    if c.stamp.trusted && !archive.quarter_pending() && (boundary.is_some() || archive.failing()) {
        feed.history_processed(c.stamp.ms);
    }
    feed.set_history_error(archive.failing() || recorder.checkpoint_failing());
    Ok((values, boundary.unwrap_or(false)))
}
