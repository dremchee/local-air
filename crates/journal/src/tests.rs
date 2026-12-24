use super::*;

fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("air-journal-{}-{label}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn time_is_utc_with_fixed_width() {
    assert_eq!(time(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(time(951_782_400_000), "2000-02-29T00:00:00.000Z");
    assert_eq!(time(1_797_847_502_123), "2026-12-21T10:05:02.123Z");
    assert_eq!(time(1_797_847_502_123).len(), 24);
}

#[test]
fn a_line_has_no_control_characters_and_a_short_area() {
    let text = line(0, "panel", "air_display::ui::wifi", "a\nb\tc \n");
    assert_eq!(text, "1970-01-01T00:00:00.000Z panel ui::wifi: a b c\n");
    let long = line(0, "station", "air_service", &"x".repeat(1000));
    assert_eq!(long.matches('x').count(), MESSAGE);
}

#[test]
fn a_full_file_replaces_the_rotated_copy() {
    let dir = scratch("rotate");
    let record = "y".repeat(1000) + "\n";
    for _ in 0..(3 * LIMIT as usize / record.len()) {
        write(&dir, "panel", &record).unwrap();
    }
    let current = fs::metadata(dir.join("panel.log")).unwrap().len();
    let rotated = fs::metadata(dir.join("panel.log.1")).unwrap().len();
    assert!(current <= LIMIT && rotated <= LIMIT);
    assert!(size(&dir) <= 2 * LIMIT);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reading_merges_processes_by_time_and_clearing_keeps_the_switch() {
    let dir = scratch("read");
    write(&dir, "station", &line(2_000, "station", "s", "second")).unwrap();
    write(&dir, "panel", &line(1_000, "panel", "p", "first")).unwrap();
    write(&dir, "panel", &line(3_000, "panel", "p", "third")).unwrap();
    fs::write(dir.join("panel.log.1"), line(500, "panel", "p", "rotated")).unwrap();
    fs::write(dir.join(MARKER), []).unwrap();
    let text = read(&dir).unwrap();
    let words: Vec<_> = text
        .lines()
        .map(|l| l.rsplit(' ').next().unwrap())
        .collect();
    assert_eq!(words, ["rotated", "first", "second", "third"]);

    clear(&dir).unwrap();
    assert_eq!(read(&dir).unwrap(), "");
    assert_eq!(size(&dir), 0);
    assert!(enabled(&dir));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn switching_creates_and_removes_only_the_marker() {
    let root = scratch("switch");
    let dir = root.join(DIR);
    assert!(!enabled(&dir));
    assert_eq!(read(&dir).unwrap(), "");
    set_enabled(&dir, true).unwrap();
    assert!(enabled(&dir));
    write(&dir, "panel", "kept\n").unwrap();
    set_enabled(&dir, false).unwrap();
    set_enabled(&dir, false).unwrap();
    assert!(!enabled(&dir));
    assert_eq!(read(&dir).unwrap(), "kept\n");
    fs::remove_dir_all(root).unwrap();
}
