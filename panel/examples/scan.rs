//! Run once on CGS1, using the panel's scan path. Never join, forget or list names.
use air_display::{
    wifi::{Command, Event},
    wifi_driver::WifiDriver,
};
use std::time::{Duration, Instant};

fn main() -> Result<(), &'static str> {
    let driver = WifiDriver::new();
    let start = Instant::now();
    if driver.send(Command::Scan).is_err() {
        return Err("could not start scan");
    }
    loop {
        if let Some(event) = driver.poll() {
            if let Event::Networks(rows) = event {
                println!(
                    "networks={} connected={} elapsed_ms={}",
                    rows.len(),
                    rows.iter().filter(|n| n.connected).count(),
                    start.elapsed().as_millis()
                );
                return Ok(());
            }
            return Err("scan failed");
        }
        if start.elapsed() > Duration::from_secs(16) {
            driver.cancel();
            return Err("scan timeout");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
