//! A plausible room for the screenshots: the simulator keeps readings flat,
//! which makes charts and colour bands uninformative.
//!
//! Each reading follows a daily curve through fixed points: CO₂ builds up
//! overnight and drops when the window opens in the morning, cooking in the
//! evening raises tVOC and PM2.5. Small deterministic ripples keep bars apart.
use serde_json::{json, Value};

const QUARTER_MS: i64 = 900_000;
const DAY_MS: i64 = 86_400_000;

/// A reading, its value at each hour of the day and the ripple amplitude.
type Curve = (&'static str, &'static [(f64, f64)], f64);

/// Curves by local hour.
const CURVES: [Curve; 5] = [
    (
        "co2",
        &[
            (0., 1000.),
            (3., 1100.),
            (6.5, 1180.),
            (7.25, 1210.),
            (7.75, 560.),
            (9., 480.),
            (13., 530.),
            (17., 500.),
            (19., 700.),
            (20.5, 880.),
            (22., 820.),
            (23., 900.),
            (24., 1000.),
        ],
        18.,
    ),
    (
        "temperature",
        &[
            (0., 22.6),
            (6., 21.9),
            (7.5, 21.2),
            (9., 22.4),
            (15., 23.8),
            (20., 23.5),
            (24., 22.6),
        ],
        0.15,
    ),
    (
        "humidity",
        &[
            (0., 47.),
            (7., 49.),
            (7.75, 41.),
            (12., 43.),
            (19., 46.),
            (20., 52.),
            (24., 47.),
        ],
        0.6,
    ),
    (
        "tvoc",
        &[
            (0., 120.),
            (7., 95.),
            (18.5, 130.),
            (19.5, 420.),
            (21., 200.),
            (24., 120.),
        ],
        8.,
    ),
    (
        "pm25",
        &[(0., 6.), (18.8, 7.), (19.3, 24.), (20.5, 9.), (24., 6.)],
        0.8,
    ),
];

fn curve(points: &[(f64, f64)], hour: f64) -> f64 {
    let i = points
        .iter()
        .position(|p| p.0 > hour)
        .unwrap_or(points.len() - 1)
        .max(1);
    let ((h0, v0), (h1, v1)) = (points[i - 1], points[i]);
    v0 + (v1 - v0) * ((hour - h0) / (h1 - h0)).clamp(0., 1.)
}

/// The reading at a quarter-hour, with a day-to-day swing for the month chart.
fn reading(key: &str, at_ms: i64, offset_h: f64) -> f64 {
    let (_, points, ripple) = CURVES.iter().find(|c| c.0 == key).unwrap();
    let local = at_ms as f64 / 3.6e6 + offset_h;
    let (day, hour) = (local.div_euclid(24.), local.rem_euclid(24.));
    let n = at_ms as f64 / QUARTER_MS as f64;
    let base = curve(points, hour);
    let swing = 1. + 0.12 * (day * 1.3).sin();
    let mean = curve(points, 12.);
    let value = mean + (base - mean) * swing + ripple * ((n * 1.7).sin() + 0.6 * (n * 0.37).sin());
    let round = |v: f64, step: f64| (v / step).round() * step;
    match key {
        "temperature" | "humidity" => round(value, 0.1),
        _ => value.round(),
    }
}

fn indices(co2: f64, temperature: f64) -> (i64, i64) {
    let poa = (100. - (co2 - 600.).max(0.) / 12.).clamp(30., 100.).round() as i64;
    ((temperature - 23.).round() as i64, poa)
}

fn local_minute(at_ms: i64, offset_h: f64) -> i64 {
    ((at_ms as f64 / 60_000. + offset_h * 60.).round() as i64).rem_euclid(24 * 60)
}

/// The demo clock: the panel ties the weather example to the simulated time.
pub fn demo_end_ms(state: &Value) -> Option<i64> {
    Some(state["forecast"]["clock_s"].as_i64()? * 1000)
}

/// Replace the simulated readings, end both charts at `end_ms` and blank
/// the quarter-hours listed in `gaps` as local minutes after midnight.
pub fn stage(
    state: &mut Value,
    day: &mut Value,
    month: &mut Value,
    end_ms: i64,
    offset_h: f64,
    gaps: &[i64],
) {
    for (key, ..) in CURVES {
        let value = reading(key, end_ms, offset_h);
        let sensor = &mut state["sensors"][key];
        sensor["value"] = value.into();
        sensor["raw"] = value.into();
    }
    let (pmv, poa) = indices(
        reading("co2", end_ms, offset_h),
        reading("temperature", end_ms, offset_h),
    );
    state["indices"] = json!({ "pmv": pmv, "poa": poa });

    let quarters: Vec<i64> = (0..96).map(|i| end_ms - (95 - i) * QUARTER_MS).collect();
    let blank = |at: i64| gaps.contains(&local_minute(at, offset_h));
    for (key, ..) in CURVES {
        day["sensors"][key] = quarters
            .iter()
            .map(|&at| {
                if blank(at) {
                    Value::Null
                } else {
                    reading(key, at, offset_h).into()
                }
            })
            .collect();
    }
    let (pmv, poa): (Vec<Value>, Vec<Value>) = quarters
        .iter()
        .map(|&at| {
            if blank(at) {
                return (Value::Null, Value::Null);
            }
            let (pmv, poa) = indices(
                reading("co2", at, offset_h),
                reading("temperature", at, offset_h),
            );
            (pmv.into(), poa.into())
        })
        .unzip();
    day["indices"] = json!({ "pmv": pmv, "poa": poa });

    // Each day of the month chart covers a UTC day, the last one up to `end_ms`.
    let midnight = end_ms.div_euclid(DAY_MS) * DAY_MS;
    let first_quarter = quarters[0];
    let range = |d: i64| {
        let start = midnight - (29 - d) * DAY_MS;
        (0..96)
            .map(move |q| start + q * QUARTER_MS)
            .filter(move |&at| at <= end_ms && (at < first_quarter || !blank(at)))
    };
    let mut counts = air_display::history::BandCounts::default();
    let mut span = |key, d: i64, values: Vec<f64>| {
        if values.is_empty() {
            return Value::Null;
        }
        for &v in &values {
            counts.record(key, d as usize, v);
        }
        let min = values.iter().cloned().fold(f64::MAX, f64::min);
        let max = values.iter().cloned().fold(f64::MIN, f64::max);
        json!({ "min": min, "max": max })
    };
    for (key, ..) in CURVES {
        month["sensors"][key] = (0..30)
            .map(|d| {
                span(
                    key,
                    d,
                    range(d).map(|at| reading(key, at, offset_h)).collect(),
                )
            })
            .collect();
    }
    for (index, pick) in [("pmv", 0), ("poa", 1)] {
        month["indices"][index] = (0..30)
            .map(|d| {
                span(
                    index,
                    d,
                    range(d)
                        .map(|at| {
                            let i = indices(
                                reading("co2", at, offset_h),
                                reading("temperature", at, offset_h),
                            );
                            [i.0, i.1][pick] as f64
                        })
                        .collect(),
                )
            })
            .collect();
    }
    month["daily_averages"] = json!(counts.daily_averages());
    month["band_counts"] = json!(counts);
    // The panel expects the month chart to end where the current UTC day
    // starts, as the simulator reports it.
    day["end_ms"] = end_ms.into();
    month["end_ms"] = (end_ms.div_euclid(DAY_MS) * DAY_MS).into();
    for chart in [day, month] {
        chart["now_ms"] = end_ms.into();
    }
}
