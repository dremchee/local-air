use super::*;
use crate::location::Selection;
use serde_json::json;

// Moscow noon, the same instant the outdoor tests use.
const NOON: i64 = 1_797_411_600;

fn forecast_ui() -> Preview {
    let mut ui = Preview::new().unwrap();
    ui.app.screen.prefs.location = Selection::from_key("Europe/Moscow");
    ui.app.sync_display_time(Some(NOON));
    let skies = [
        "sun",
        "partly_cloudy",
        "cloud",
        "rain",
        "snow",
        "partly_cloudy_night",
    ];
    let hourly: Vec<_> = (0..24)
        .map(|i| {
            json!({"at_s": NOON + i * 3600, "temp": -12 + i % 9,
                "sky": skies[i as usize % 6], "aqi": 20 + i * 7 % 160})
        })
        .collect();
    let daily: Vec<_> = (0..15)
        .map(|i| {
            json!({"at_s": NOON + i * 86_400, "low": -10 + i % 5, "high": -2 + i % 7,
                "day": skies[i as usize % 6], "night": "moon",
                "aqi_min": 20 + i * 5, "aqi_max": 60 + i * 9})
        })
        .collect();
    let report = json!({"status":"ready", "city":"Europe/Moscow", "source":"open_meteo_v1",
        "issued_s":NOON, "hourly":hourly, "uv":1, "daily":daily});
    ui.app.outdoor_update(Some(Ok(&report)));
    assert!(ui.app.outdoor_ready());
    ui
}

/// Pixels that differ by more than rounding. Labels fading at an edge are
/// blended by the strip and by egui with the same weights.
fn differ(a: &[Pixel], b: &[Pixel]) -> usize {
    a.iter()
        .zip(b)
        .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 2))
        .count()
}

fn frame(ui: &mut Preview, direct: bool) -> Vec<Pixel> {
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    DISABLED.set(direct);
    ui.render(&mut pixels).unwrap();
    DISABLED.set(false);
    pixels
}

#[test]
fn cached_chart_tiles_match_the_direct_renderer_at_every_offset() {
    let mut ui = forecast_ui();
    for aqi in [false, true] {
        for daily in [false, true] {
            ui.app.open_forecast_chart(aqi, daily);
            // Offsets cross tile edges, labels cut by either screen edge and
            // a drag that reverses into an evicted tile.
            for offset in [0, 1, 61, 62, 124, 359, 600, 719, 720, 1500, 3, 0] {
                ui.app.navigation.scroll = offset as f32;
                let cached = frame(&mut ui, false);
                assert!(ui.egui.forecast_strip.is_some());
                let direct = frame(&mut ui, true);
                assert!(ui.egui.forecast_strip.is_none());
                // Icon edges are antialiased from float geometry, so a few
                // pixels change with the offset even in the direct renderer.
                // A missing or extra label differs by hundreds of pixels.
                let diff = differ(&cached, &direct);
                assert!(
                    diff < 300,
                    "aqi={aqi} daily={daily} offset={offset} diff={diff}"
                );
                // Warm the cache again for the next offset.
                frame(&mut ui, false);
            }
        }
    }
}

#[test]
fn a_new_report_or_unit_replaces_the_cached_tiles() {
    let mut ui = forecast_ui();
    ui.app.open_forecast_chart(false, false);
    ui.app.navigation.scroll = 200.;
    let celsius = frame(&mut ui, false);
    ui.app.screen.prefs.units.fahrenheit = true;
    let fahrenheit = frame(&mut ui, false);
    assert!(celsius != fahrenheit);
    let direct = frame(&mut ui, true);
    assert!(differ(&fahrenheit, &direct) < 300);
}

#[test]
fn elastic_forecast_keeps_the_strip_at_both_edges() {
    let mut ui = forecast_ui();
    use std::time::Duration;
    for (aqi, daily) in [(false, false), (true, false), (false, true), (true, true)] {
        ui.app.open_forecast_chart(aqi, daily);
        let limit = ui.app.horizontal_limit();
        for (edge, direction) in [(0., -1.), (limit, 1.)] {
            ui.app.navigation.scroll = edge;
            frame(&mut ui, false);
            ui.app
                .navigation
                .motion
                .down(Duration::from_millis(10), edge);
            ui.app.navigation.scroll = ui.app.navigation.motion.scroll_list(
                Duration::from_millis(50),
                edge + direction * 128.,
                limit,
                false,
                false,
            );
            assert_eq!(ui.app.navigation.scroll, edge);
            let cached = frame(&mut ui, false);
            assert!(ui.egui.forecast_strip.is_some());
            let direct = frame(&mut ui, true);
            let diff = differ(&cached, &direct);
            assert!(
                diff < 300,
                "aqi={aqi} daily={daily} edge={edge} diff={diff}"
            );
            ui.app.navigation.motion.cancel();
        }
    }
}

#[test]
fn the_left_edge_shades_more_as_the_content_scrolls() {
    let bg = [10, 20, 30, 255];
    let shaded = |strength| {
        let mut frame = vec![[250; 4]; SIDE * 2];
        shade_left_edge(&mut frame, 1, 1, strength, bg);
        frame
    };
    assert!(shaded(0.) == vec![[250; 4]; SIDE * 2]);
    let half = shaded(0.5);
    let full = shaded(1.);
    // Only the second row and the shadow columns change.
    assert!(full[..SIDE + 1].iter().take(SIDE).all(|p| *p == [250; 4]));
    assert!(full[SIDE + SHADE..].iter().all(|p| *p == [250; 4]));
    // Darker towards the edge, and darker the further the content scrolled.
    assert!(full[SIDE][0] < 20);
    assert!(full[SIDE][0] < full[SIDE + 30][0]);
    assert!(full[SIDE + 30][0] < full[SIDE + SHADE - 1][0]);
    assert!(full[SIDE + 10][0] < half[SIDE + 10][0]);
    // Alpha stays as it was.
    assert_eq!(full[SIDE][3], 250);
}
