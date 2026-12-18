//! One-shot requests scoped to a single live MQTT connection.
use std::{
    fs::{self, File},
    io::{self, Read},
    os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::UnixDatagram,
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    Empty,
    Unconfirmed,
}

struct Socket {
    socket: UnixDatagram,
    path: PathBuf,
    identity: (u64, u64),
    id: u64,
}

impl Socket {
    fn bind(dir: &Path, prefix: &str) -> io::Result<Self> {
        let meta = fs::symlink_metadata(dir)?;
        if !meta.is_dir() || meta.mode() & 0o7777 != 0o700 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut bytes = [0; 8];
        let mut random = File::open("/dev/urandom")?;
        while bytes == [0; 8] {
            random.read_exact(&mut bytes)?;
        }
        let id = u64::from_ne_bytes(bytes);
        let path = dir.join(format!("{prefix}{id:016x}"));
        let socket = UnixDatagram::bind(&path)?;
        let bound = fs::symlink_metadata(&path)?;
        if !bound.file_type().is_socket() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self {
            socket,
            path,
            id,
            identity: (bound.dev(), bound.ino()),
        })
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path)
            .is_ok_and(|m| m.file_type().is_socket() && (m.dev(), m.ino()) == self.identity)
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub struct Endpoint(Socket);

pub struct Request {
    socket: UnixDatagram,
    peer: PathBuf,
    result: Outcome,
}

impl Endpoint {
    pub fn bind(dir: &Path) -> io::Result<Self> {
        let server = Socket::bind(dir, "report-")?;
        server.socket.set_nonblocking(true)?;
        Ok(Self(server))
    }

    pub fn token(&self) -> u64 {
        self.0.id
    }

    pub fn take(&self) -> Option<Request> {
        let mut data = [0; 2];
        let (n, from) = self.0.socket.recv_from(&mut data).ok()?;
        let peer = from.as_pathname()?;
        let id = peer.file_name()?.to_str()?.strip_prefix("reply-")?;
        if &data[..n] != b"?"
            || peer.parent() != self.0.path.parent()
            || id.len() != 16
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let socket = self.0.socket.try_clone().ok()?;
        // A queued request may outlive its sender, even with a stale socket file.
        socket.send_to(b"+", peer).ok()?;
        Some(Request {
            socket,
            peer: peer.into(),
            result: Outcome::Unconfirmed,
        })
    }
}

impl Request {
    pub fn finish(mut self, result: Outcome) {
        self.result = result;
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        let data = match self.result {
            Outcome::Sent => b"S",
            Outcome::Empty => b"E",
            Outcome::Unconfirmed => b"U",
        };
        let _ = self.socket.send_to(data, &self.peer);
    }
}

pub fn send(dir: &Path, token: u64) -> io::Result<Outcome> {
    if token == 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let client = Socket::bind(dir, "reply-")?;
    let socket = &client.socket;
    socket.set_write_timeout(Some(Duration::from_millis(100)))?;
    socket.connect(dir.join(format!("report-{token:016x}")))?;
    socket.send(b"?")?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let receive = || {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(io::ErrorKind::TimedOut)?;
        socket.set_read_timeout(Some(remaining))?;
        let mut data = [0; 2];
        match socket.recv(&mut data)? {
            1 => Ok(data[0]),
            _ => Err(io::Error::from(io::ErrorKind::InvalidData)),
        }
    };
    if receive()? != b'+' {
        return Err(io::ErrorKind::InvalidData.into());
    }
    match receive()? {
        b'S' => Ok(Outcome::Sent),
        b'E' => Ok(Outcome::Empty),
        b'U' => Ok(Outcome::Unconfirmed),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::{DirBuilderExt, PermissionsExt},
        thread,
    };

    #[test]
    fn closing_a_socket_preserves_its_replacement() {
        let dir = Path::new("/tmp").join(format!("report-rebind-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let old = Endpoint::bind(&dir).unwrap();
        let path = old.0.path.clone();
        fs::remove_file(&path).unwrap();
        let replacement = UnixDatagram::bind(&path).unwrap();
        drop(old);
        let kept = path.exists();
        drop(replacement);
        fs::remove_dir_all(dir).unwrap();
        assert!(kept);
    }

    #[test]
    fn report_once_per_live_request() {
        let dir = Path::new("/tmp").join(format!("report-test-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let server = Endpoint::bind(&dir).unwrap();
        let token = server.token();
        assert_ne!(token, 0);
        assert!(server.take().is_none());
        for result in [
            Some(Outcome::Sent),
            Some(Outcome::Empty),
            Some(Outcome::Unconfirmed),
            None,
        ] {
            thread::scope(|scope| {
                let panel = scope.spawn(|| send(&dir, token));
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    if let Some(request) = server.take() {
                        if let Some(value) = result {
                            request.finish(value);
                        }
                        break;
                    }
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(1));
                }
                assert_eq!(
                    panel.join().unwrap().unwrap(),
                    result.unwrap_or(Outcome::Unconfirmed)
                );
                assert!(server.take().is_none());
            });
        }
        let client = Socket::bind(&dir, "reply-").unwrap();
        client.socket.send_to(b"?", &server.0.path).unwrap();
        drop(client);
        assert!(server.take().is_none());
        drop(server);
        let next = Endpoint::bind(&dir).unwrap();
        assert_ne!(next.token(), token);
        assert!(send(&dir, token).is_err());
        assert!(next.take().is_none());
        drop(next);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o750)).unwrap();
        assert!(Endpoint::bind(&dir).is_err());
        assert!(send(&dir, token).is_err());
        fs::remove_dir(dir).unwrap();
    }
}
