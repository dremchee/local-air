//! Offscreen comparison. Never controls the LCD, sensors, or stored settings.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod egl;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod renderer;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod replay;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod scene;

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn main() -> air_display::Result<()> {
    replay::run()
}
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn main() {
    eprintln!("This example requires Linux with glibc and the device Mali driver.");
    std::process::exit(1);
}
