//! Type "tap X Y" or "wait MS" on stdin. Each step writes one 720 x 720
//! frame to a private directory. No display device or network is opened.
use air_display::{locale::Locale, nav::Page, offset::View, touch::Pointer, Preview, Result, SIDE};
use air_service::simulation::Snapshot;
use std::{
    env, fs,
    io::{self, BufRead},
    path::Path,
};

fn tap(ui: &mut Preview, x: f32, y: f32) {
    ui.app.input(Pointer::button(x, y, true));
    ui.app.input(Pointer::button(x, y, false));
}

fn open(locale: Locale) -> Result<Preview> {
    let mut ui = Preview::new()?;
    ui.app.screen.prefs.locale = locale;
    ui.app.reset_demo_at(0)?;
    ui.app.input(Pointer::Down((630., 360.).into()));
    ui.app.input(Pointer::Move((120., 360.).into()));
    ui.app.input(Pointer::Up((120., 360.).into()));
    tap(&mut ui, 550., 350.);
    let (_, at) = air_display::nav::menu_tap(Page::Offset(View::Sensors)).unwrap();
    tap(&mut ui, at.x, at.y);
    tap(&mut ui, 360., 360.);
    if ui.app.navigation.page != Page::Offset(View::Reset) {
        return Err("sensor menu unreachable".into());
    }
    Ok(ui)
}

fn step(ui: &mut Preview, now: u64, command: &str) -> Result<Snapshot> {
    let mut at = now;
    match command.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["tap", x, y] => {
            let coordinate = |s: &str| -> Result<f32> {
                let n = s.parse::<u16>()?;
                if n >= SIDE as u16 {
                    return Err("coordinate outside LCD".into());
                }
                Ok(f32::from(n))
            };
            tap(ui, coordinate(x)?, coordinate(y)?);
        }
        ["wait", ms] => {
            let delta = ms.parse::<u64>()?;
            if delta > 86_400_000 {
                return Err("maximum step is one virtual day".into());
            }
            at = now.checked_add(delta).ok_or("time overflow")?;
        }
        _ => return Err("use tap X Y or wait MS".into()),
    }
    ui.app.reset_demo_at(at)
}

fn save(ui: &mut Preview, dir: &Path, i: usize, s: &Snapshot) -> Result<()> {
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels)?;
    let dest = dir.join(format!("{i:03}.png"));
    let file = fs::File::create_new(&dest)?;
    let mut png = png::Encoder::new(io::BufWriter::new(file), SIDE as u32, SIDE as u32);
    png.set_color(png::ColorType::Rgb);
    let mut writer = png.write_header()?;
    let rgb: Vec<_> = pixels.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
    writer.write_image_data(&rgb)?;
    writer.finish()?;
    let state = s.reset.ok_or("missing reset status")?;
    println!(
        "{}  {} ms  CO2 {:?} {} ms  tVOC {:?} {} ms",
        dest.display(),
        s.now_ms,
        state.co2.phase,
        state.co2.remaining_ms,
        state.tvoc.phase,
        state.tvoc.remaining_ms
    );
    Ok(())
}

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let output = args.next().ok_or("usage: reset_session DIR [LANG]")?;
    let locale = serde_json::from_value(serde_json::Value::String(
        args.next().unwrap_or_else(|| "ru".into()),
    ))?;
    let dir = Path::new(&output);
    fs::create_dir_all(dir)?;
    let mut ui = open(locale)?;
    let mut s = ui.app.reset_demo_at(0)?;
    save(&mut ui, dir, 0, &s)?;
    for (i, line) in io::stdin().lock().lines().enumerate() {
        s = step(&mut ui, s.now_ms, &line?)?;
        save(&mut ui, dir, i + 1, &s)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use air_service::{
        model::Status,
        simulation::{reset::Phase, Scenario, Simulation},
    };

    #[test]
    fn both_dialogs_allow_cancellation_while_all_channels_continue() -> Result<()> {
        let mut ui = open(Locale::Ru)?;
        let prefs = ui.app.screen.prefs;
        let mut warm = Simulation::new(Scenario::Warm, true);
        let mut now = 0;
        for (row, view) in [(160., View::ResetTvoc), (260., View::ResetCo2)] {
            tap(&mut ui, 300., row);
            tap(&mut ui, 360., 660.);
            tap(&mut ui, 525., 660.); // A second release before the dialog frame.
            let state = ui.app.reset_demo_at(now)?;
            let report = state.reset.unwrap();
            let phase = if row == 160. {
                report.tvoc.phase
            } else {
                report.co2.phase
            };
            assert_eq!(phase, Phase::Confirm);
            assert_eq!(ui.app.navigation.page, Page::Offset(view));
            // No activation under a drag, a tap in the gap or a covered back arrow.
            ui.app.input(Pointer::Down((195., 660.).into()));
            ui.app.input(Pointer::Up((525., 660.).into()));
            tap(&mut ui, 360., 660.);
            tap(&mut ui, 60., 60.);
            now += 350_000;
            let still = ui.app.reset_demo_at(now)?;
            assert_eq!(still.reset, Some(report));
            assert_eq!(still.sensors, warm.advance_to(now).sensors);
            assert_eq!(ui.app.navigation.page, Page::Offset(view));
            let s = step(&mut ui, now, "tap 195 660")?;
            let result = s.reset.unwrap();
            assert_eq!(
                if row == 160. {
                    result.tvoc.phase
                } else {
                    result.co2.phase
                },
                Phase::Cancelled
            );
            assert_eq!(s.sensors, still.sensors);
            tap(&mut ui, 60., 60.);
            assert_eq!(ui.app.navigation.page, Page::Offset(View::Reset));
        }
        assert_eq!(prefs, ui.app.screen.prefs);
        assert!(!ui.app.maintenance.reset_pending);
        Ok(())
    }

    #[test]
    fn separate_confirmations_drive_a_five_minute_and_a_four_hour_timer() -> Result<()> {
        let mut ui = open(Locale::En)?;
        for cmd in [
            "tap 300 160",
            "tap 360 660",
            "tap 525 660",
            "tap 60 60",
            "tap 300 260",
            "tap 360 660",
        ] {
            step(&mut ui, 0, cmd)?;
        }
        let before = ui.app.reset_demo_at(20_000)?;
        assert_eq!(before.sensors.tvoc.remaining_ms, 14_380_000);
        assert_eq!(before.sensors.co2.status, Status::Collecting);
        let started = step(&mut ui, 20_000, "tap 525 660")?;
        assert_eq!(started.sensors.co2.value, None);
        assert_eq!(started.sensors.co2.remaining_ms, 300_000);
        step(&mut ui, 20_000, "tap 360 660")?;
        let half = step(&mut ui, 20_000, "wait 150000")?;
        assert_eq!(half.sensors.co2.remaining_ms, 150_000);
        assert_eq!(half.sensors.tvoc.remaining_ms, 14_230_000);
        assert!(half.sensors.pm25.polls > started.sensors.pm25.polls);
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels)?;
        assert_eq!(pixels[603 * SIDE + 200], [255; 4]);
        assert_ne!(pixels[603 * SIDE + 520], [255; 4]);
        let done = step(&mut ui, 170_000, "wait 150000")?;
        assert_eq!(done.sensors.co2.sampled_ms, Some(320_000));
        assert_eq!(done.reset.unwrap().co2.phase, Phase::Finished);
        assert_eq!(done.sensors.tvoc.value, None);
        step(&mut ui, 320_000, "tap 60 60")?;
        let again = step(&mut ui, 320_000, "tap 300 160")?;
        assert_eq!(again.sensors.tvoc.remaining_ms, 14_080_000);
        assert_eq!(ui.app.navigation.page, Page::Offset(View::ResetTvoc));
        let end = step(&mut ui, 320_000, "wait 14080000")?;
        assert_eq!(end.sensors.tvoc.sampled_ms, Some(14_400_000));
        assert_eq!(end.reset.unwrap().tvoc.phase, Phase::Finished);
        assert!(!ui.app.maintenance.reset_pending);
        Ok(())
    }

    #[test]
    fn ordinary_updates_discard_the_interactive_session() -> Result<()> {
        for simulated in [true, false] {
            let mut ui = open(Locale::Ru)?;
            step(&mut ui, 0, "tap 300 260")?;
            let open = step(&mut ui, 0, "tap 360 660")?;
            assert_eq!(open.reset.unwrap().co2.phase, Phase::Confirm);
            let mut snapshot = serde_json::to_value(open)?;
            snapshot["simulated"] = simulated.into();
            ui.app.observe(&snapshot)?;
            tap(&mut ui, 525., 570.);
            tap(&mut ui, 360., 660.);
            assert_eq!(ui.app.navigation.page, Page::Offset(View::ResetCo2));
            assert!(!ui.app.maintenance.reset_pending);
            assert_eq!(
                ui.app.reset_demo_at(0)?.reset.unwrap().co2.phase,
                Phase::Idle
            );
        }
        Ok(())
    }
}
