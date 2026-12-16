//! Sample the current DRM framebuffer ID without acquiring master, mapping
//! pixels or opening input devices. Run from the station working directory.
#![deny(unsafe_code)]

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("scanout_intervals requires CGS1 Linux");
    std::process::exit(2);
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use drm::control::Device;
    use std::{
        fs,
        os::fd::{AsFd, BorrowedFd},
        thread::sleep,
        time::{Duration, Instant},
    };
    struct Card(fs::File);
    impl AsFd for Card {
        fn as_fd(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
    }
    impl drm::Device for Card {}
    impl Device for Card {}

    let seconds: u64 = std::env::args().nth(1).ok_or("missing duration")?.parse()?;
    if !(5..=60).contains(&seconds) {
        return Err("expected 5..60 seconds".into());
    }
    let card = Card(fs::File::open("/dev/dri/card0")?);
    let res = card.resource_handles()?;
    let &[id] = res.crtcs() else {
        return Err("expected a single controller".into());
    };
    let fb = || -> Result<_, Box<dyn std::error::Error>> {
        let c = card.get_crtc(id)?;
        if c.mode().map(|m| m.size()) != Some((720, 720)) {
            return Err("unexpected scanout".into());
        }
        Ok(c.framebuffer().ok_or("no scanout")?)
    };
    let mut previous = fb()?;
    let mut changes = Vec::with_capacity(60 * seconds as usize);
    let mut reports = Vec::new();
    let mut health = String::new();
    let mut next = Duration::ZERO;
    let mut last = Duration::ZERO;
    let mut longest = Duration::ZERO;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(seconds) {
        let current = fb()?;
        let now = start.elapsed();
        longest = longest.max(now - last);
        if current != previous {
            // The change occurred between the last two observations.
            changes.push((last.as_micros(), now.as_micros()));
            previous = current;
        }
        last = now;
        if now >= next {
            let text = fs::read_to_string("panel.health")?;
            if text != health {
                health = text;
                reports.push((now.as_micros(), health.trim().to_owned()));
            }
            next = now + Duration::from_millis(100);
        }
        sleep(Duration::from_millis(2));
    }
    println!(
        "duration_us={} max_gap_us={} flips={}",
        last.as_micros(),
        longest.as_micros(),
        changes.len()
    );
    for (time, report) in reports {
        println!("health {time} {report}");
    }
    for (left, right) in changes {
        println!("flip {left} {right}");
    }
    Ok(())
}
