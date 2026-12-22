//! Operations that the supervisor runs for the panel. The panel connects to a
//! socket in the private session directory, sends one request and waits for
//! one result. Closing its side cancels the operation, and so does its exit.
//! An older supervisor has no socket, and then the panel works on its own.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::Shutdown,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
};

const SOCKET: &str = "wifi.sock";
/// The largest message. Escapes can make a name or a password six times longer.
const MAX_LINE: u64 = 2048;
/// How long either side waits for the other to say its first word.
const GREETING: Duration = Duration::from_secs(3);
/// Longer than any operation with its rollback.
const LIMIT: Duration = Duration::from_secs(120);

/// A service that does not know a request refuses it, so each new operation is
/// one more variant. The names never change.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Connect {
        ssid: String,
        password: String,
        security: Security,
        hidden: bool,
    },
    /// Join a saved network.
    Saved {
        ssid: String,
    },
    Forget {
        ssid: String,
    },
    /// Rejoin after a lost link without changing the profile.
    Reconnect {},
    /// Finish what an interrupted operation or a reset left, and adopt the
    /// networks saved by earlier panels. Sent when a panel starts.
    Recover {},
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reply {
    Accepted,
    Refused,
    Connected,
    Forgotten,
    Recovered,
    Failed(Failure),
}

impl Request {
    /// Scanning changes nothing and stays with the panel.
    fn new(operation: Operation) -> std::result::Result<Self, Operation> {
        Ok(match operation {
            Operation::Edit(Command::Connect {
                ssid,
                password,
                security,
                hidden,
            }) => Self::Connect {
                ssid,
                password,
                security,
                hidden,
            },
            Operation::Edit(Command::Saved { ssid }) => Self::Saved { ssid },
            Operation::Edit(Command::Forget { ssid }) => Self::Forget { ssid },
            Operation::Reconnect => Self::Reconnect {},
            Operation::Edit(Command::Scan) => return Err(operation),
        })
    }

    /// None for the recovery, which reports no result to the user.
    fn operation(self) -> Option<Operation> {
        Some(match self {
            Self::Connect {
                ssid,
                password,
                security,
                hidden,
            } => Command::Connect {
                ssid,
                password,
                security,
                hidden,
            }
            .into(),
            Self::Saved { ssid } => Command::Saved { ssid }.into(),
            Self::Forget { ssid } => Command::Forget { ssid }.into(),
            Self::Reconnect {} => Operation::Reconnect,
            Self::Recover {} => return None,
        })
    }
}

fn send(mut stream: &UnixStream, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    stream.write_all(&line)
}

/// Serve the session in `dir`, the working directory of the supervisor.
/// Operations run one at a time and never hold up the sensors.
pub fn serve(dir: &Path) -> io::Result<()> {
    let listener = listen(dir)?;
    for stream in listener.incoming() {
        let answered = stream.and_then(|stream| {
            answer(&stream, |operation, cancelled| {
                let station = Station::detect(Path::new("."), 0).ok_or(Failure::Unavailable)?;
                match operation {
                    Some(operation) => super::run(operation, cancelled, Some(&station)).map(Some),
                    None => station.start(cancelled).map(|()| None),
                }
            })
        });
        if let Err(e) = answered {
            air_journal::note!("Wi-Fi request: {e}");
            thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

fn listen(dir: &Path) -> io::Result<UnixListener> {
    let path = dir.join(SOCKET);
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

fn answer(
    stream: &UnixStream,
    run: impl FnOnce(Option<Operation>, Arc<AtomicBool>) -> Result<Option<Event>>,
) -> io::Result<()> {
    stream.set_read_timeout(Some(GREETING))?;
    stream.set_write_timeout(Some(GREETING))?;
    let mut line = Vec::new();
    BufReader::new(stream.take(MAX_LINE)).read_until(b'\n', &mut line)?;
    let Ok(request) = serde_json::from_slice::<Request>(&line) else {
        return send(stream, &Reply::Refused);
    };
    send(stream, &Reply::Accepted)?;
    stream.set_read_timeout(None)?;
    let cancelled = Arc::new(AtomicBool::new(false));
    let result = thread::scope(|scope| {
        // The panel sends nothing more. The end of its side is a cancellation.
        thread::Builder::new()
            .name("wifi-cancel".into())
            .spawn_scoped(scope, || {
                let mut stream = stream;
                let _ = stream.read(&mut [0]);
                cancelled.store(true, Ordering::Release);
            })?;
        let result = run(request.operation(), cancelled.clone());
        stream.shutdown(Shutdown::Read)?;
        io::Result::Ok(result)
    })?;
    send(
        stream,
        &match result {
            Ok(None) => Reply::Recovered,
            Ok(Some(Event::Connected)) => Reply::Connected,
            Ok(Some(Event::Forgotten)) => Reply::Forgotten,
            Ok(Some(Event::Error(e))) | Err(e) => Reply::Failed(e),
            Ok(Some(Event::Networks(_))) => Reply::Failed(Failure::Unavailable),
        },
    )
}

/// Let the supervisor run `operation`. Gives it back if this session has no
/// such service, and then nothing has been started.
pub(super) fn delegate(
    station: &Station,
    operation: Operation,
    cancelled: &AtomicBool,
) -> std::result::Result<Result<Event>, Operation> {
    let request = Request::new(operation)?;
    match ask(station, &request, cancelled) {
        Some(Reply::Connected) => Ok(Ok(Event::Connected)),
        Some(Reply::Forgotten) => Ok(Ok(Event::Forgotten)),
        Some(Reply::Failed(e)) => Ok(Err(e)),
        Some(_) => Ok(Err(Failure::Unavailable)),
        None => request
            .operation()
            .map_or(Ok(Err(Failure::Unavailable)), Err),
    }
}

/// Let the supervisor recover the session. False if the panel has to.
pub(super) fn recover(station: &Station, cancelled: &AtomicBool) -> bool {
    ask(station, &Request::Recover {}, cancelled).is_some()
}

/// None if the session has no service or the service refused the request.
fn ask(station: &Station, request: &Request, cancelled: &AtomicBool) -> Option<Reply> {
    let stream = station.service()?;
    match converse(&stream, request, cancelled) {
        Ok(Reply::Refused) => None,
        Ok(reply) => Some(reply),
        Err(_) => Some(Reply::Failed(Failure::Unavailable)),
    }
}

/// The refusal or the final result. After a cancellation it still waits for the
/// result, because the supervisor returns to the previous network first.
fn converse(stream: &UnixStream, request: &Request, cancelled: &AtomicBool) -> io::Result<Reply> {
    stream.set_read_timeout(Some(Duration::from_millis(100)))?;
    stream.set_write_timeout(Some(GREETING))?;
    send(stream, request)?;
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    let mut accepted = false;
    let mut told = false;
    let start = Instant::now();
    loop {
        if !told && cancelled.load(Ordering::Acquire) {
            stream.shutdown(Shutdown::Write)?;
            told = true;
        }
        match reader.read_until(b'\n', &mut line) {
            Ok(_) if line.ends_with(b"\n") => match serde_json::from_slice(&line)? {
                Reply::Accepted if !accepted => {
                    accepted = true;
                    line.clear();
                }
                reply => return Ok(reply),
            },
            Ok(_) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                let limit = if accepted { LIMIT } else { GREETING };
                if start.elapsed() >= limit {
                    return Err(io::ErrorKind::TimedOut.into());
                }
            }
            Err(e) => return Err(e),
        }
    }
}

impl Station {
    fn service(&self) -> Option<UnixStream> {
        let path = self.dir.join(SOCKET);
        let m = fs::symlink_metadata(&path).ok()?;
        if !m.file_type().is_socket() || m.uid() != self.uid || m.mode() & 0o077 != 0 {
            return None;
        }
        UnixStream::connect(path).ok()
    }
}

#[cfg(test)]
mod tests;
