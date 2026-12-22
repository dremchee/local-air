//! What a client may ask of the Wi-Fi service. The supervisor
//! runs changes of the network, and the panel runs them itself in a session of
//! an older supervisor. The rules are listed in station/docs/NETWORK.md.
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

/// The LCD, the web and the driver accept the same names and passwords.
pub fn valid_ssid(s: &str) -> bool {
    (1..=32).contains(&s.len()) && !s.chars().any(char::is_control)
}

/// A ready WPA key in hexadecimal.
pub(crate) fn valid_psk(s: &[u8]) -> bool {
    s.len() == 64 && s.iter().all(u8::is_ascii_hexdigit)
}

/// A WPA passphrase or a ready key.
pub fn valid_password(s: &[u8]) -> bool {
    valid_psk(s) || ((8..=63).contains(&s.len()) && s.iter().all(|b| (32..=126).contains(b)))
}

impl Security {
    /// Whether a network of this kind can be joined with `password`.
    pub fn accepts(self, password: &str) -> bool {
        match self {
            Self::Open => password.is_empty(),
            _ => self.supported() && valid_password(password.as_bytes()),
        }
    }
}
