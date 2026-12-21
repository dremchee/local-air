//! What a client may ask of the Wi-Fi service. The panel runs operations in
//! its own process today. The rules are listed in station/docs/NETWORK.md.
use super::*;

/// The service gives every accepted operation exactly one terminal event.
pub enum Operation {
    Edit(Command),
    /// Rejoin a saved network after a lost link. The profile stays the same.
    Reconnect,
}

impl From<Command> for Operation {
    fn from(command: Command) -> Self {
        Self::Edit(command)
    }
}

/// Why an operation was not started. No terminal event follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Another operation has not reported its result yet.
    Busy,
    /// This session cannot do it.
    Unsupported,
    /// The worker could not start.
    Unavailable,
}

/// When a client stops waiting for a command. Longer than association and
/// DHCP together. The service still finishes its rollback after that.
pub const PATIENCE: Duration = Duration::from_secs(55);
