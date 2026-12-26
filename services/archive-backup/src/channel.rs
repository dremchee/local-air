//! One private socket per operation. The service can run before the collector
//! starts. No listener, caller-supplied path, SQL or network write endpoint.
use crate::{decode, Quarter, MAX_BYTES, MAX_RECORD};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Command, Stdio},
    time::Duration,
};

pub const FLAG: &str = "--archive-v1";
// The settings record is an array of bytes in the message. Leave room for
// four characters per byte and the envelope around the portable archive.
const LIMIT: usize = MAX_BYTES + 4 * MAX_RECORD + 128;
const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Request {
    Read,
    Pending,
    Merge {
        #[serde(deserialize_with = "decode")]
        rows: Vec<Quarter>,
        record: Vec<u8>,
    },
    Finish(Vec<u8>),
}

#[derive(Serialize, Deserialize)]
pub enum Reply {
    Rows(#[serde(deserialize_with = "decode")] Vec<Quarter>),
    Pending(Option<Vec<u8>>),
    Added(usize),
    Finished,
}

fn configure(stream: &UnixStream) -> io::Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))
}

fn send(stream: &mut UnixStream, message: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(message)?;
    if bytes.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
    stream.write_all(&bytes)
}

fn receive<T: DeserializeOwned>(stream: &mut UnixStream) -> io::Result<T> {
    let mut len = [0; 4];
    stream.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; len];
    stream.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}

pub fn call(request: Request) -> Result<Reply, u16> {
    let mut command = Command::new(device_paths::Programs::running().service_path());
    command.env_clear().arg(FLAG);
    run(&mut command, &request).map_err(|_| 503u16)?
}

fn run(command: &mut Command, request: &Request) -> io::Result<Result<Reply, u16>> {
    let (mut client, server) = UnixStream::pair()?;
    configure(&client)?;
    let mut child = command
        .stdin(Stdio::from(OwnedFd::from(server)))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Command retains the remote socket until dropped or reconfigured.
    command.stdin(Stdio::null());
    let result = (|| {
        let mut ready = [0];
        client.read_exact(&mut ready)?;
        if ready != [1] {
            return Err(io::ErrorKind::InvalidData.into());
        }
        send(&mut client, request)?;
        receive(&mut client)
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    if !child.wait()?.success() {
        return Err(io::ErrorKind::BrokenPipe.into());
    }
    result
}

#[cfg(feature = "storage")]
pub fn serve() -> io::Result<()> {
    use std::{os::fd::AsFd, path::Path};
    let socket = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    serve_at(Path::new(device_paths::CONFIG), socket)
}

#[cfg(feature = "storage")]
fn serve_at(dir: &std::path::Path, mut stream: UnixStream) -> io::Result<()> {
    configure(&stream)?;
    // Acquire the lock BEFORE accepting any bytes. If the panel dies with
    // a merge in flight, a new recovery cannot see an uncommitted transaction
    // as absent and clear its marker. An orphan without a request sees EOF.
    let lock = std::fs::File::open(dir)?;
    lock.try_lock().map_err(io::Error::from)?;
    stream.write_all(&[1])?;
    let request = receive(&mut stream)?;
    let response = if matches!(request, Request::Merge { .. } | Request::Finish(_))
        && !dir
            .join(device_paths::RESTORE_MARKER)
            .symlink_metadata()?
            .is_file()
    {
        Err(409)
    } else {
        handle(dir, request, None)
    };
    send(&mut stream, &response)
}

#[cfg(feature = "storage")]
pub fn handle(
    dir: &std::path::Path,
    request: Request,
    before_commit: Option<fn()>,
) -> Result<Reply, u16> {
    use crate::storage;
    match request {
        Request::Read => storage::read(dir).map(Reply::Rows),
        Request::Pending => storage::pending(dir).map(Reply::Pending),
        Request::Merge { rows, record } => {
            storage::merge_pending(dir, &rows, &record, before_commit).map(Reply::Added)
        }
        Request::Finish(record) => storage::finish(dir, &record).map(|()| Reply::Finished),
    }
}

#[cfg(all(test, feature = "storage"))]
mod tests;
