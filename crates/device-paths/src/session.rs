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

/// The state of wlan0 as the supervisor saw it, absent when it does not know.
/// The panel removes it when it takes `wifi.lock`, because the report no
/// longer holds after a change.
pub const WIFI_STATUS: &str = "wifi.status";
/// How old a report may be. The supervisor renews it every five seconds.
const WIFI_STATUS_AGE_MS: u64 = 8000;
/// The largest report. A network name takes at most 128 escaped bytes.
pub const WIFI_STATUS_MAX: u64 = 512;

/// A report made at `now_ms` of the monotonic clock from a STATUS reply of
/// wpa_supplicant. The first line holds the version and the time.
pub fn wifi_report(status: &str, now_ms: u64) -> String {
    let mut report = format!("1 {now_ms}\n");
    for line in status.lines() {
        if ["wpa_state=", "id=", "ssid=", "ip_address="]
            .iter()
            .any(|field| line.starts_with(field))
        {
            report.push_str(line);
            report.push('\n');
        }
    }
    report
}

/// The STATUS lines of a current report, or None for the reader to look itself.
pub fn read_wifi_report(report: &str, now_ms: u64) -> Option<&str> {
    let (header, status) = report.split_once('\n')?;
    let at = header.strip_prefix("1 ")?.parse().ok()?;
    (now_ms.checked_sub(at)? <= WIFI_STATUS_AGE_MS).then_some(status)
}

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
    fn a_wifi_report_keeps_four_fields_and_expires() {
        let status = "bssid=00:11:22:33:44:55\nssid=home\nid=1\nwpa_state=COMPLETED\n\
                      ip_address=192.0.2.1\naddress=66:77:88:99:aa:bb\n";
        let report = wifi_report(status, 10_000);
        assert_eq!(
            report,
            "1 10000\nssid=home\nid=1\nwpa_state=COMPLETED\nip_address=192.0.2.1\n"
        );
        let body = report.split_once('\n').unwrap().1;
        assert_eq!(read_wifi_report(&report, 10_000), Some(body));
        assert_eq!(read_wifi_report(&report, 18_000), Some(body));
        // Too old, or from before a reboot.
        assert_eq!(read_wifi_report(&report, 18_001), None);
        assert_eq!(read_wifi_report(&report, 9_999), None);
        for bad in ["", "1", "1 \n", "2 10000\nid=1\n", "10000\nid=1\n"] {
            assert_eq!(read_wifi_report(bad, 10_000), None, "{bad:?}");
        }
    }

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
