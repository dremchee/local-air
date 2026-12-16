//! One unauthenticated sample from the selected time server. The caller handles
//! corroboration and retry policy. This module never reads or sets the wall clock.
use std::{
    fs::File,
    io::{self, ErrorKind, Read},
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_millis(900);
const HEADER: usize = 48;
const SECOND: u64 = 1 << 32; // NTP 32.32 fixed-point ticks
const UNIX_EPOCH_NTP: u32 = 2_208_988_800;
const START: u32 = 1_577_836_800; // 2020-01-01 UTC
const END: u32 = 4_102_444_800; // 2100-01-01 UTC, exclusive

// A UDP port rejection and an explicit response from the server both
// represent a refusal. Only the latter carries an NTP rate limit.
#[derive(Debug)]
pub(super) struct KissOfDeath;

impl std::fmt::Display for KissOfDeath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SNTP server requested backoff")
    }
}

impl std::error::Error for KissOfDeath {}

pub(super) fn refused(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|e| e.is::<KissOfDeath>())
}

pub(super) fn query(server: SocketAddrV4) -> io::Result<(Instant, u64)> {
    let deadline = Instant::now() + TIMEOUT;
    let remaining = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or(ErrorKind::TimedOut)
    };
    let mut request = [0; HEADER];
    request[0] = 0x23; // NTPv4 client

    // The server echoes this random transmit field as its origin timestamp.
    File::open("/dev/urandom")?.read_exact(&mut request[40..])?;
    if request[40..] == [0; 8] {
        return Err(ErrorKind::InvalidData.into());
    }

    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect(server)?; // Filter by both source address and port (RFC 9109).
    socket.set_write_timeout(Some(remaining()?))?;
    let sent = Instant::now();
    if socket.send(&request)? != HEADER {
        return Err(ErrorKind::WriteZero.into());
    }
    socket.set_read_timeout(Some(remaining()?))?;
    // One extra byte detects truncated datagrams with unsupported extensions.
    let mut response = [0; HEADER + 1];
    let len = socket.recv(&mut response)?;
    let received = Instant::now();
    if received > deadline {
        return Err(ErrorKind::TimedOut.into());
    }
    let ms = sample(&response[..len], &request[40..], received - sent)?;
    Ok((received, ms))
}

// Resolve both sides of the 2036 rollover without an RTC. Our entire accepted
// window fits in the first 2^32 seconds after the Unix epoch.
fn unix_ticks(field: &[u8]) -> io::Result<u64> {
    let raw = u64::from_be_bytes(field.try_into().unwrap());
    let ticks = raw.wrapping_sub(u64::from(UNIX_EPOCH_NTP) * SECOND);
    let seconds = (ticks / SECOND) as u32;
    if raw == 0 || !(START..END).contains(&seconds) {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(ticks)
}

fn sample(packet: &[u8], nonce: &[u8], elapsed: Duration) -> io::Result<u64> {
    if packet.len() != HEADER
        || !matches!((packet[0] >> 3) & 7, 3 | 4)
        || packet[0] & 7 != 4
        || &packet[24..32] != nonce
    {
        return Err(ErrorKind::InvalidData.into());
    }
    // Check origin even on a Kiss-o'-Death reply (RFC 8633 §5.4). Never
    // process its timestamps or use a server-supplied retry interval.
    if packet[1] == 0 {
        return Err(io::Error::new(ErrorKind::ConnectionRefused, KissOfDeath));
    }
    if packet[0] >> 6 == 3 || packet[1] >= 16 || elapsed > TIMEOUT {
        return Err(ErrorKind::InvalidData.into());
    }

    // RFC 5905 §8: subtract server processing before halving the path delay.
    let rx = unix_ticks(&packet[32..40])?;
    let tx = unix_ticks(&packet[40..48])?;
    let processing = tx.checked_sub(rx).ok_or(ErrorKind::InvalidData)?;
    // Round up to the nearest NTP tick so an exact millisecond does not
    // become the previous millisecond when the final result is truncated.
    let round_trip = (elapsed.as_nanos() as u64 * SECOND).div_ceil(1_000_000_000);
    let delay = round_trip
        .checked_sub(processing)
        .ok_or(ErrorKind::InvalidData)?;

    // Both root fields are 16.16 seconds. Treat negative root delays as
    // excessive too, so they cannot cancel dispersion. MAXDIST is one second.
    let short_ticks = |bytes: &[u8]| u64::from(u32::from_be_bytes(bytes.try_into().unwrap())) << 16;
    let root_delay = short_ticks(&packet[4..8]);
    let dispersion = short_ticks(&packet[8..12]);
    let utc = tx + delay.div_ceil(2);
    if (root_delay + delay) / 2 + dispersion > SECOND || utc >= u64::from(END) * SECOND {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok((utc / SECOND) * 1000 + (utc % SECOND) * 1000 / SECOND)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::SocketAddr, thread};

    const NONCE: [u8; 8] = *b"12345678";
    const ROLLOVER: u32 = 2_085_978_496;

    fn stamp(seconds: u32, fraction: u32) -> [u8; 8] {
        let ntp = u64::from(seconds.wrapping_add(UNIX_EPOCH_NTP));
        ((ntp << 32) | u64::from(fraction)).to_be_bytes()
    }

    fn reply(time: [u8; 8]) -> [u8; HEADER] {
        let mut bytes = [0; HEADER];
        bytes[0] = 0x24;
        bytes[1] = 2;
        bytes[24..32].copy_from_slice(&NONCE);
        bytes[32..40].copy_from_slice(&time);
        bytes[40..48].copy_from_slice(&time);
        bytes
    }

    #[test]
    fn loopback_accepts_only_the_connected_server() {
        let server = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let SocketAddr::V4(addr) = server.local_addr().unwrap() else {
            unreachable!()
        };
        let handle = thread::spawn(move || {
            let mut request = [0; HEADER + 1];
            let (n, peer) = server.recv_from(&mut request).unwrap();
            assert_eq!(n, HEADER);
            assert_eq!(request[0], 0x23);
            assert_eq!(request[1..40], [0; 39]);
            assert_ne!(request[40..48], [0; 8]);
            let mut packet = reply(stamp(START, 0));
            packet[24..32].copy_from_slice(&request[40..48]);
            let other = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            other.send_to(&packet, peer).unwrap();
            packet[32..40].copy_from_slice(&stamp(START + 1, 0));
            packet[40..48].copy_from_slice(&stamp(START + 1, 0));
            server.send_to(&packet, peer).unwrap();
        });
        let before = Instant::now();
        let result = query(addr);
        handle.join().unwrap();
        let (received, utc) = result.unwrap();
        assert!((before..=Instant::now()).contains(&received));
        assert_eq!(utc / 1000, u64::from(START + 1));
    }

    #[test]
    fn subtracts_processing_across_2036_rollover() {
        let mut packet = reply(stamp(ROLLOVER - 1, 0xe000_0000));
        packet[0] = 0x5c; // v3 server, leap announced
        packet[40..48].copy_from_slice(&stamp(ROLLOVER, 0x2000_0000));
        let utc = sample(&packet, &NONCE, Duration::from_millis(300)).unwrap();
        assert_eq!(utc, 2_085_978_496_150);
    }

    #[test]
    fn enforces_calendar_limits_including_path_delay() {
        for seconds in [START - 1, END, u32::MAX] {
            assert!(sample(&reply(stamp(seconds, 0)), &NONCE, Duration::ZERO).is_err());
        }
        let last = reply(stamp(END - 1, u32::MAX));
        assert_eq!(
            sample(&last, &NONCE, Duration::ZERO).unwrap(),
            4_102_444_799_999
        );
        assert!(sample(&last, &NONCE, Duration::from_millis(2)).is_err());
    }

    #[test]
    fn checks_origin_before_kiss_of_death() {
        let mut packet = reply([0; 8]);
        packet[0] |= 0xc0;
        packet[1] = 0;
        packet[12..16].copy_from_slice(b"RATE");
        let error = |nonce: &[u8]| sample(&packet, nonce, Duration::ZERO).unwrap_err().kind();
        assert_eq!(error(&[0; 8]), ErrorKind::InvalidData);
        assert_eq!(error(&NONCE), ErrorKind::ConnectionRefused);
        assert!(refused(
            &sample(&packet, &NONCE, Duration::ZERO).unwrap_err()
        ));
        assert!(!refused(&ErrorKind::ConnectionRefused.into()));
    }

    #[test]
    fn rejects_bad_headers_timestamps_and_distance() {
        let good = reply(stamp(START, 0));
        let reject = |p: &[u8]| {
            assert_eq!(
                sample(p, &NONCE, Duration::from_millis(100))
                    .unwrap_err()
                    .kind(),
                ErrorKind::InvalidData
            );
        };
        reject(&good[..47]);
        reject(&[good.as_slice(), &[1]].concat());
        for (index, bad) in [
            (0, 0x14),
            (0, 0x2c),
            (0, 0x23),
            (0, 0xe4),
            (1, 16),
            (4, 0xff),
            (5, 2),
            (9, 1),
            (24, 0),
            (39, 1),   // transmit one NTP tick before receive
            (44, 128), // 500 ms processing in a 100 ms exchange
        ] {
            let mut packet = good;
            packet[index] = bad;
            reject(&packet);
        }
        for offset in [32, 40] {
            let mut packet = good;
            packet[offset..offset + 8].fill(0);
            reject(&packet);
        }
        assert!(sample(&good, &NONCE, Duration::from_secs(1)).is_err());
    }
}
