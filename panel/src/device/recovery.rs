//! File transport for clock recovery in the station's private working directory.
use air_display::datetime::RecoveryOutcome;
use rustix::{
    fd::OwnedFd,
    fs::{self, AtFlags, FileType, Mode, OFlags},
    io::Errno,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, ErrorKind, Read},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

const VERSION: u8 = 1;
const EARLIEST_S: u64 = 1_577_836_800; // 2020-01-01 UTC
const END_S: u64 = 4_102_444_800; // 2100-01-01 UTC
const JSON_LIMIT: u64 = 256;
const STOPS: [&str; 4] = [
    "panel.stop",
    "shutdown.request",
    "station.stop",
    "return.request",
];

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Offer {
    version: u8,
    poll: u64,
    min_ms: u64,
}

#[derive(Serialize)]
struct Request<'a> {
    version: u8,
    session: &'a str,
    poll: u64,
    utc_s: i64,
}

#[derive(Deserialize)]
struct Response {
    version: u8,
    poll: u64,
    status: Status,
    // Older stations acknowledged the system clock only.
    #[serde(default)]
    rtc_saved: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Accepted,
    Invalid,
    Failed,
}

pub(crate) fn offer(dir: &Path) -> Option<(u64, u64)> {
    let dir = directory(dir).ok()?;
    let token = session(&dir).ok()?;
    let offered = read_offer(&dir).ok()?;
    (session(&dir).ok()? == token).then_some((offered.poll, offered.min_ms))
}

pub(crate) fn send(dir: &Path, utc_s: i64) -> io::Result<u64> {
    let dir = directory(dir)?;
    let token = session(&dir)?;
    let offered = read_offer(&dir)?;
    let valid_time = u64::try_from(utc_s).is_ok_and(|seconds| {
        (EARLIEST_S..END_S).contains(&seconds) && seconds * 1000 >= offered.min_ms
    });
    if !valid_time {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "clock time outside offer",
        ));
    }

    let (temp, mut file) = temporary(&dir)?;
    let publish = (|| {
        fs::fchmod(&file, Mode::RUSR | Mode::WUSR)?;
        serde_json::to_writer(
            &mut file,
            &Request {
                version: VERSION,
                session: &token,
                poll: offered.poll,
                utc_s,
            },
        )?;
        file.sync_all()?;

        if response(&dir, offered.poll).is_some() {
            return Err(io::Error::new(
                ErrorKind::AlreadyExists,
                "clock poll already answered",
            ));
        }
        if read_offer(&dir)? != offered || session(&dir)? != token {
            return Err(io::Error::new(
                ErrorKind::WouldBlock,
                "clock offer or session changed",
            ));
        }
        fs::linkat(&dir, temp.as_str(), &dir, "clock.request", AtFlags::empty())?;
        Ok(offered.poll)
    })();
    let _ = fs::unlinkat(&dir, temp.as_str(), AtFlags::empty());
    publish
}

pub(crate) fn result(dir: &Path, poll: u64) -> Option<RecoveryOutcome> {
    let dir = directory(dir).ok()?;
    let token = session(&dir).ok()?;
    let status = response(&dir, poll)?;
    (session(&dir).ok()? == token).then_some(status)
}

fn directory(dir: &Path) -> io::Result<OwnedFd> {
    Ok(fs::open(
        dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?)
}

fn session(dir: &OwnedFd) -> io::Result<String> {
    let bytes = read_small(dir, "shutdown.token", 37)?;
    if bytes.len() != 37
        || !bytes.iter().enumerate().all(|(i, &b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            36 => b == b'\n',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "invalid shutdown token",
        ));
    }
    for stop in STOPS {
        match fs::statat(dir, stop, AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => (),
            Err(err) => return Err(err.into()),
            Ok(_) => {
                return Err(io::Error::new(
                    ErrorKind::Interrupted,
                    "station is stopping",
                ))
            }
        }
    }
    String::from_utf8(bytes[..36].to_vec())
        .map_err(|err| io::Error::new(ErrorKind::InvalidData, err))
}

fn read_offer(dir: &OwnedFd) -> io::Result<Offer> {
    let offer: Offer = read_json(dir, "clock.offer")?;
    if offer.version != VERSION
        || offer.poll == 0
        || !(EARLIEST_S * 1000..END_S * 1000).contains(&offer.min_ms)
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "invalid clock offer",
        ));
    }
    Ok(offer)
}

fn response(dir: &OwnedFd, poll: u64) -> Option<RecoveryOutcome> {
    let response: Response = read_json(dir, "clock.result").ok()?;
    if response.version != VERSION || poll == 0 || response.poll != poll {
        return None;
    }
    Some(match response.status {
        Status::Accepted => RecoveryOutcome::Accepted {
            rtc_saved: response.rtc_saved,
        },
        Status::Invalid | Status::Failed => RecoveryOutcome::Rejected,
    })
}

fn read_json<T: DeserializeOwned>(dir: &OwnedFd, name: &str) -> io::Result<T> {
    serde_json::from_slice(&read_small(dir, name, JSON_LIMIT)?)
        .map_err(|err| io::Error::new(ErrorKind::InvalidData, err))
}

fn read_small(dir: &OwnedFd, name: &str, limit: u64) -> io::Result<Vec<u8>> {
    let invalid = || io::Error::new(ErrorKind::InvalidData, "invalid station file");
    let before = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    if FileType::from_raw_mode(before.st_mode) != FileType::RegularFile
        || before.st_size as u64 > limit
    {
        return Err(invalid());
    }
    let file = fs::openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let opened = fs::fstat(&file)?;
    if FileType::from_raw_mode(opened.st_mode) != FileType::RegularFile
        || (opened.st_dev, opened.st_ino) != (before.st_dev, before.st_ino)
        || opened.st_size as u64 > limit
    {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    File::from(file).take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid());
    }
    Ok(bytes)
}

fn temporary(dir: &OwnedFd) -> io::Result<(String, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..8 {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!(".clock.request.{}.{n}", std::process::id());
        match fs::openat(
            dir,
            name.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ) {
            Err(Errno::EXIST) => continue,
            Err(err) => return Err(err.into()),
            Ok(file) => return Ok((name, File::from(file))),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        "clock temporary name unavailable",
    ))
}

#[cfg(test)]
mod tests;
