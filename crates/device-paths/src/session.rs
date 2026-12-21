//! Files of one appliance session, in the private directory that the launcher
//! creates for each boot. The collector and the panel can be of different
//! versions, so a name or a format here never changes.

/// One-use ticket of the running session. The collector removes it when it
/// accepts a shutdown.
pub const SHUTDOWN_TOKEN: &str = "shutdown.token";
/// A copy of the ticket asks for a shutdown. Never replaced once present.
pub const SHUTDOWN_REQUEST: &str = "shutdown.request";

/// Written by the collector while it can accept a manual date.
pub const CLOCK_OFFER: &str = "clock.offer";
/// The owner's date, written by the panel in reply to one offer.
pub const CLOCK_REQUEST: &str = "clock.request";
/// The collector's answer to that request.
pub const CLOCK_RESULT: &str = "clock.result";
/// `version` in all three clock files.
pub const CLOCK_VERSION: u8 = 1;

/// A lowercase UUID and a line feed, as the kernel prints it.
pub fn valid_ticket(bytes: &[u8]) -> bool {
    bytes.len() == 37
        && bytes.iter().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            36 => *b == b'\n',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_is_one_lowercase_uuid_line() {
        let good = "baeb5cc5-fcf0-40be-9375-74b01edce627\n";
        assert!(valid_ticket(good.as_bytes()));
        for bad in [
            "",
            good.trim(),
            &good.to_uppercase(),
            &good.replace('-', "0"),
            &good.replace('b', "g"),
            &good.replace('\n', "0"),
            &format!("{good}\n"),
        ] {
            assert!(!valid_ticket(bad.as_bytes()), "{bad:?}");
        }
    }
}
