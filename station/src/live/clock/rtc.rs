//! Persist a confirmed UTC correction in the RK816. A failed write does not
//! invalidate the two independent checks of Linux time.
#[cfg(any(test, target_os = "linux"))]
fn persist(
    expected_ms: u64,
    linux_ms: impl Fn() -> Option<u64>,
    write: impl FnOnce() -> bool,
    read_s: impl FnOnce() -> Option<u64>,
) -> bool {
    let Some(before) = linux_ms().filter(|t| t.abs_diff(expected_ms) <= 250) else {
        return false;
    };
    // Factory BusyBox is 32-bit. Never let a successful Linux time64 call
    // cause an out-of-range calendar to wrap in the RTC helper.
    if before / 1000 >= i32::MAX as u64 || !write() {
        return false;
    }
    let Some(rtc) = read_s() else {
        return false;
    };
    let Some(after) = linux_ms() else {
        return false;
    };
    (before..=before + 1000).contains(&after) && rtc.abs_diff(after / 1000) <= 1
}

#[cfg(all(target_os = "linux", not(test)))]
pub(super) fn save(expected_ms: u64) -> bool {
    use std::{
        fs,
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    if !fs::read_to_string("/sys/class/rtc/rtc0/name").is_ok_and(|s| s.trim() == "rk816") {
        return false;
    }
    persist(
        expected_ms,
        || crate::live::direct::now_ms().ok(),
        || {
            let Ok(mut child) = Command::new("/sbin/hwclock")
                .args(["-w", "-u"])
                .env_clear()
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                return false;
            };
            let end = Instant::now() + Duration::from_millis(600);
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => return status.success(),
                    Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(10)),
                    _ => {
                        let _ = child.kill();
                        // SIGKILL lands asynchronously and a dropped Child is
                        // never reaped, so wait for it off this thread rather
                        // than leave a zombie for the life of the station.
                        thread::spawn(move || {
                            let _ = child.wait();
                        });
                        return false;
                    }
                }
            }
        },
        || {
            fs::read_to_string("/sys/class/rtc/rtc0/since_epoch")
                .ok()?
                .trim()
                .parse()
                .ok()
        },
    )
}

#[cfg(any(test, not(target_os = "linux")))]
pub(super) fn save(_: u64) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readback_must_agree_with_the_confirmed_second() {
        let t = 1_797_000_000_950;
        for (hw, ok) in [
            (Some(t / 1000), true),
            (Some(t / 1000 + 1), true),
            (Some(t / 1000 + 2), false),
            (None, false),
        ] {
            assert_eq!(persist(t, || Some(t), || true, || hw), ok);
        }
        assert!(!persist(t, || Some(t), || false, || panic!()));
        for bad in [None, Some(t + 251), Some(0)] {
            assert!(!persist(t, || bad, || panic!(), || panic!()));
        }
        let future = 2_200_000_000_000;
        assert!(!persist(future, || Some(future), || panic!(), || panic!()));
    }
}
