use super::*;
use crate::location::Selection;
use serde_json::json;

// Moscow noon, the same instant the outdoor tests use.
const NOON: i64 = 1_797_411_600;

fn forecast_ui() -> Egui {
    let mut ui = Egui::new().unwrap();
    ui.nav.screen.prefs.location = Selection::from_key("Europe/Moscow");
    ui.nav.sync_display_time(Some(NOON));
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
    ui.nav.outdoor_update(Some(Ok(&report)));
    assert!(ui.nav.outdoor_ready());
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

fn frame(ui: &mut Egui, direct: bool) -> Vec<Pixel> {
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
            ui.nav.open_forecast_chart(aqi, daily);
            // Offsets cross tile edges, labels cut by either screen edge and
            // a drag that reverses into an evicted tile.
            for offset in [0, 1, 61, 62, 124, 359, 600, 719, 720, 1500, 3, 0] {
                ui.nav.scroll = offset as f32;
                let cached = frame(&mut ui, false);
                assert!(ui.forecast_strip.is_some());
                let direct = frame(&mut ui, true);
                assert!(ui.forecast_strip.is_none());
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
    ui.nav.open_forecast_chart(false, false);
    ui.nav.scroll = 200.;
    let celsius = frame(&mut ui, false);
    ui.nav.screen.prefs.units.fahrenheit = true;
    let fahrenheit = frame(&mut ui, false);
    assert!(celsius != fahrenheit);
    let direct = frame(&mut ui, true);
    assert!(differ(&fahrenheit, &direct) < 300);
}

#[test]
fn labels_fade_towards_either_edge_and_vanish_when_cut() {
    assert_eq!(edge_alpha(100., 200.), 1.);
    assert_eq!(edge_alpha(30., 100.), 0.5);
    assert_eq!(edge_alpha(600., 690.), 0.5);
    assert_eq!(edge_alpha(-5., 50.), 0.);
    assert_eq!(edge_alpha(680., 730.), 0.);
}
