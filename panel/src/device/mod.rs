#[cfg(any(target_os = "linux", test))]
mod battery;
#[cfg(any(target_os = "linux", test))]
mod clock;
#[cfg(target_os = "linux")]
pub(crate) mod panel;
#[cfg(any(target_os = "linux", test))]
mod preferences;
#[cfg(any(target_os = "linux", test))]
mod recovery;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod station_panel;
#[cfg(all(test, not(target_os = "linux")))]
#[path = "panel/station_poll.rs"]
mod station_poll;
#[cfg(all(test, not(target_os = "linux")))]
#[path = "panel/trace.rs"]
mod trace;
