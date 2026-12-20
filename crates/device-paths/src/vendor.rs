//! Recognize the CGS1 firmware executables and shell entry points by basename.

// The autonomous launcher owns the complete session. Keep the old boot
// probe limited to the display owner and its watchdog.
pub fn vendor_process(name: &[u8], station: bool) -> bool {
    matches!(name, b"watchdog.sh" | b"SnowApp")
        || station
            && matches!(
                name,
                b"miio_client"
                    | b"miio_helper"
                    | b"miio.sh"
                    | b"miio_client_helper_nomqtt.sh"
                    | b"miio_client_hel"
                    | b"miio_recv_line"
                    | b"miio_send_line"
            )
}

pub fn vendor_command(cmdline: &[u8], station: bool) -> bool {
    let mut argv = cmdline
        .split(|b| *b == 0)
        .map(|arg| arg.rsplit(|b| *b == b'/').next().unwrap_or_default());
    let command = match argv.next() {
        Some(b"ash" | b"sh") => argv.next(),
        Some(b"busybox") if matches!(argv.next(), Some(b"sh" | b"ash")) => argv.next(),
        first => first,
    };
    command.is_some_and(|name| vendor_process(name, station))
}

/// CO2Runner::run on the CGS1. An unknown or duplicate selector is not a
/// reason to probe a different bus.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Co2 {
    Scd30,
    S8,
}

impl Co2 {
    pub fn from_settings(ini: &str) -> Option<Self> {
        let mut fields = ini
            .lines()
            .filter_map(|line| line.strip_prefix("co2_type="));
        match (fields.next(), fields.next()) {
            (Some("1"), None) => Some(Self::Scd30),
            (Some("2"), None) => Some(Self::S8),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Scd30 => "Sensirion SCD30",
            Self::S8 => "Senseair S8",
        }
    }
}
