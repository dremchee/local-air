//! Device services shared by the panel and web interface.
pub mod addon;
pub mod backup;
pub(crate) mod diagnostics;
pub(crate) mod installation;
pub mod online;
pub(crate) mod ota;
pub mod package;
pub mod update;
pub mod wifi;

/// An upload, download, backup or restore is running.
pub fn busy() -> bool {
    ota::BUSY.load(std::sync::atomic::Ordering::Acquire)
}
