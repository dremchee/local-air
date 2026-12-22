//! Offscreen comparison. Never controls the LCD, sensors, or stored settings.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod addon;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[path = "../../src/device/panel/gpu/egl.rs"]
mod egl;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod load;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[path = "../../src/device/panel/gpu/renderer.rs"]
mod renderer;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod replay;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod rows;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod scene;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod shader;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod verify;

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn main() -> air_display::Result<()> {
    match std::env::args().nth(1).as_deref() {
        None => replay::run(),
        Some("--rows") => rows::run(),
        Some("--shader") => shader::run(),
        Some("--addon") => addon::run("./addon"),
        Some("--load-cpu") => load::run(false),
        Some("--load-mali") => load::run(true),
        Some("--verify-pages") => verify::run(false),
        Some("--verify-charts") => verify::run(true),
        Some(_) => Err(
            "Usage: gpu_bench [--rows|--shader|--addon|--verify-pages|--verify-charts|--load-cpu|--load-mali]"
                .into(),
        ),
    }
}
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn main() {
    eprintln!("This example requires Linux with glibc and the device Mali driver.");
    std::process::exit(1);
}
