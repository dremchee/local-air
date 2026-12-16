//! Exercise the station's idle wait without any LCD, evdev, network or sensor access.
//! Two private socket pairs stand in for the touch controller and power button.
use air_display::{
    input::idle,
    screen::{Mode, Preferences, Screen},
};
use std::{
    io,
    os::unix::net::UnixDatagram,
    thread,
    time::{Duration, Instant},
};

fn wake(
    touch: &UnixDatagram,
    power: &UnixDatagram,
    sender: &UnixDatagram,
    receiver: &UnixDatagram,
) -> io::Result<Duration> {
    thread::scope(|scope| {
        let signal = scope.spawn(|| {
            thread::sleep(Duration::from_millis(32));
            let sent = Instant::now();
            sender.send(b"x").map(|_| sent)
        });
        let until = Instant::now() + Duration::from_millis(400);
        let mut data = [0];
        let woke = loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            idle::wait(touch, power, left)?;
            match receiver.recv(&mut data) {
                Ok(1) if data[0] == b'x' => break Instant::now(),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e),
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        };
        let sent = signal.join().unwrap()?;
        woke.checked_duration_since(sent)
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    })
}

fn main() -> io::Result<()> {
    let (touch, finger) = UnixDatagram::pair()?;
    let (power, button) = UnixDatagram::pair()?;
    touch.set_nonblocking(true)?;
    power.set_nonblocking(true)?;
    for (name, tx, rx) in [("touch", &finger, &touch), ("power", &button, &power)] {
        let mut latencies = Vec::new();
        for _ in 0..15 {
            latencies.push(wake(&touch, &power, tx, rx)?.as_micros());
        }
        latencies.sort_unstable();
        println!(
            "{name} synthetic_wake_us median={} max={}",
            latencies[7], latencies[14]
        );
    }
    for timed in [false, true] {
        let mut screen = Screen::new(Preferences::default(), 300);
        screen.mode = Mode::Saver;
        let mut state = Duration::ZERO;
        let mut light = Duration::ZERO;
        let mut heartbeat = Duration::ZERO;
        let mut loops = 0;
        let mut calls = [0; 3];
        let start = Instant::now();
        let end = Duration::from_millis(10200);
        loop {
            let now = start.elapsed();
            if now >= end {
                break;
            }
            loops += 1;
            for (i, (timer, period)) in [
                (&mut state, 400),
                (&mut light, 1000),
                (&mut heartbeat, 5000),
            ]
            .into_iter()
            .enumerate()
            {
                if now >= *timer {
                    calls[i] += 1;
                    *timer = now + Duration::from_millis(period);
                }
            }
            let wall = Duration::from_secs(43200) + now;
            screen.tick(now, wall.as_secs() as u32, true);
            if timed {
                let due = state
                    .min(light)
                    .min(heartbeat)
                    .min(end)
                    .min(screen.next_deadline(now, wall));
                idle::wait(&touch, &power, due.saturating_sub(start.elapsed()))?;
            } else {
                thread::sleep(Duration::from_millis(8));
            }
        }
        println!(
            "timed={timed} elapsed_ms={} loops={loops} state={} light={} heartbeat={}",
            start.elapsed().as_millis(),
            calls[0],
            calls[1],
            calls[2]
        );
    }
    Ok(())
}
