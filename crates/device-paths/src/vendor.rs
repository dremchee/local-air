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
