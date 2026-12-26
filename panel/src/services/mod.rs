//! Device services shared by the panel and web interface.
pub mod addon;
pub mod backup;
pub(crate) mod diagnostics;
pub(crate) mod installation;
pub mod online;
pub(crate) mod ota;
pub mod package;
pub mod resources;
pub mod update;
pub mod wifi;

/// Call once at the start of the panel, before its web server.
pub fn reclaim_interrupted_updates() {
    // Flash can be slow, and the display need not wait.
    let spawned = std::thread::Builder::new()
        .name("ota-reclaim".into())
        .spawn(ota::reclaim_interrupted);
    if let Err(e) = spawned {
        air_journal::report!("interrupted updates not checked: {e}");
    }
}

/// An upload, download, backup or restore is running.
pub fn busy() -> bool {
    ota::BUSY.load(std::sync::atomic::Ordering::Acquire)
}
