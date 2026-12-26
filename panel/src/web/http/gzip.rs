//! Only public, immutable files from the build are compressed.
use super::{respond, response_head};
use flate2::bufread::GzDecoder;
use std::io::{self, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Encoding {
    Gzip,
    Identity,
    Unacceptable,
}

// HTTP weights are thousandths. Invalid weights do not opt a client into gzip.
fn weight(param: &str) -> u16 {
    let Some((name, value)) = param.trim().split_once('=') else {
        return 0;
    };
    let (whole, digits) = value.split_once('.').unwrap_or((value, ""));
    if !name.eq_ignore_ascii_case("q")
        || digits.len() > 3
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return 0;
    }
    match whole {
        "1" if digits.bytes().all(|b| b == b'0') => 1000,
        "0" => digits
            .bytes()
            .zip([100, 10, 1])
            .map(|(b, factor)| u16::from(b - b'0') * factor)
            .sum(),
        _ => 0,
    }
}

pub(super) fn negotiate(header: &str) -> Encoding {
    let (mut gzip, mut identity, mut wildcard) = (None, None, None);
    for entry in header.split(',') {
        let (name, q) = match entry.split_once(';') {
            Some((name, param)) => (name.trim(), weight(param)),
            None => (entry.trim(), 1000),
        };
        if name.eq_ignore_ascii_case("gzip") || name.eq_ignore_ascii_case("x-gzip") {
            gzip = Some(q);
        } else if name.eq_ignore_ascii_case("identity") {
            identity = Some(q);
        } else if name == "*" {
            wildcard = Some(q);
        }
    }
    let gzip = gzip.or(wildcard).unwrap_or(0);
    if gzip > 0 && gzip >= identity.unwrap_or(0) {
        Encoding::Gzip
    } else if identity.or(wildcard) == Some(0) {
        Encoding::Unacceptable
    } else {
        Encoding::Identity
    }
}

const VARY: &str = "Vary: Accept-Encoding\r\n";

pub(super) fn send(
    out: &mut impl Write,
    kind: &str,
    data: &[u8],
    encoding: Encoding,
) -> io::Result<()> {
    match encoding {
        Encoding::Gzip => respond(
            out,
            200,
            kind,
            data,
            "Vary: Accept-Encoding\r\nContent-Encoding: gzip\r\n",
        ),
        Encoding::Identity => {
            // ISIZE in our single-member gzip files gives the exact original
            // size (all below 4 GiB). Stream without buffering a second copy.
            let (_, size) = data
                .split_last_chunk::<4>()
                .ok_or(io::ErrorKind::InvalidData)?;
            let len = u32::from_le_bytes(*size) as usize;
            let mut out = response_head(out, 200, kind, len, VARY)?;
            io::copy(&mut GzDecoder::new(data), &mut out)?;
            out.flush()
        }
        Encoding::Unacceptable => respond(out, 406, kind, "", VARY),
    }
}

#[cfg(test)]
mod tests {
    use super::{negotiate, Encoding::*};

    #[test]
    fn encoding_preferences_and_exclusions() {
        for (header, expected) in [
            ("", Identity),
            ("br", Identity),
            ("*;q=0", Unacceptable),
            ("gzip;q=0.01, *;q=0", Gzip),
            ("gzip;q=0.9, identity;q=1.0", Identity),
            ("*;q=1, gzip;q=0.000", Identity),
            ("gzip;q=invalid", Identity),
            ("br, *", Gzip),
            ("x-gzip", Gzip),
        ] {
            assert_eq!(negotiate(header), expected, "{header}");
        }
    }
}
