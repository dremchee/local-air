//! Initial handoff and startup logo. Do not open input until the logo ends.
use super::{
    station_api::{guard, state},
    station_panel::Session,
    Panel,
};
use crate::{Pixel, Result};
use air_display::{
    app::live::{station_cycle, Live},
    ui::{BootLogo, BOOT_DURATION},
};
use std::{
    ops::ControlFlow,
    path::Path,
    thread::sleep,
    time::{Duration, Instant},
};

pub(super) fn wait_for_station(
    ids: &[String],
    session: Option<&Session>,
    begin: Instant,
) -> Result<ControlFlow<&'static str, Live>> {
    let wait = Duration::from_secs(if session.is_some() { 45 } else { 9 });
    loop {
        let valid = if let Some(session) = session {
            if let Some(reason) = session.stop_reason()? {
                return Ok(ControlFlow::Break(reason));
            }
            true
        } else {
            if Path::new("panel.stop").exists() {
                return Err("handoff timed out".into());
            }
            guard(ids).is_ok()
        };
        if begin.elapsed() > wait {
            return Err("handoff timed out".into());
        }
        if valid {
            let observed = Instant::now();
            if let Ok(s) = state() {
                if station_cycle(&s).is_some_and(|n| n != 0) {
                    return Ok(ControlFlow::Continue(Live::new(s, observed)));
                }
            }
        }
        sleep(Duration::from_millis(80));
    }
}

pub(super) fn animate(
    session: &Session,
    output: &mut Panel<'_>,
    logo: &mut BootLogo,
    pixels: &mut [Pixel],
    boot_start: Instant,
) -> Result<Option<&'static str>> {
    // Count initialization towards the first hold, but never skip the motion.
    let start = boot_start + boot_start.elapsed().saturating_sub(logo.next_frame());
    let mut check = Duration::ZERO;
    while start.elapsed() < BOOT_DURATION {
        // Keep the existing supervisor polling interval independent of frame rate.
        if start.elapsed() >= check {
            if let Some(reason) = session.stop_reason()? {
                return Ok(Some(reason));
            }
            check = start.elapsed() + Duration::from_millis(100);
        }
        if logo.advance(pixels, start.elapsed())? {
            output.present(pixels)?;
            if logo.next_frame() == BOOT_DURATION {
                // GPU shutdown can restore either of the two DRM buffers.
                output.present(pixels)?;
            }
        }
        sleep(logo.next_frame().min(check).saturating_sub(start.elapsed()));
    }
    Ok(None)
}

pub(super) fn end(reason: &str, frames: u64, releases: u64, begin: Instant) {
    println!(
        "end reason={reason} frames={frames} releases={releases} elapsed_ms={}",
        begin.elapsed().as_millis()
    );
}
