use super::*;
use std::cell::Cell;

#[test]
fn full_month_groups_all_channels_with_one_calendar_lookup_per_quarter() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    let mut query = db
        .prepare(
            "WITH RECURSIVE slots(n) AS (
                VALUES(0) UNION ALL SELECT n+1 FROM slots WHERE n < 2879
            ) SELECT n*900000, 500+n, 22+(n%3), 40, 100, n%96 FROM slots",
        )
        .unwrap();
    let lookups = Cell::new(0);
    let date = |ms| {
        lookups.set(lookups.get() + 1);
        (ms / 86_400_000_u64) as i32
    };
    let Columns {
        sensors,
        indices,
        band_counts,
    } = series_by_date(
        query.query([]).unwrap(),
        Window::Month,
        2879 * 900_000,
        &date,
        false,
        true,
    )
    .unwrap();
    let counts = band_counts.unwrap();
    let averages = counts.daily_averages();
    assert_eq!(averages["temperature"], [Some(23.); 30]);
    assert_eq!(averages.len(), 4);
    let counts = json!(counts);
    assert_eq!(counts["co2"][5], json!([21, 75, 0, 0, 0, 0, 0]));
    assert_eq!(counts["pm25"][0], json!([10, 26, 20, 40, 0, 0, 0]));
    assert_eq!(counts["pm25_cn"][0], json!([36, 40, 20, 0, 0, 0, 0]));
    for day in 0..30 {
        assert_eq!(sensors["co2"][day]["min"], (500 + day * 96) as f64);
        assert_eq!(sensors["co2"][day]["max"], (595 + day * 96) as f64);
        assert_eq!(sensors["pm25"][day], json!({"min":0.0, "max":95.0}));
        assert!(indices["pmv"][day]["min"].is_i64());
        assert!(indices["poa"][day]["max"].is_u64());
    }
    // One lookup for today, then one per row regardless of channel count.
    assert_eq!(lookups.get(), 1 + 2880);
}
