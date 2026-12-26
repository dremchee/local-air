//! Only the installed service may open the CGS1 archive. Host previews
//! and crash tests use the same storage code against a temporary directory.
use archive_backup::channel::{call, Reply, Request};
pub(super) use archive_backup::{check, decode, Quarter};
use std::path::Path;

fn request(dir: &Path, request: Request) -> Result<Reply, u16> {
    if dir == Path::new(device_paths::CONFIG) {
        return call(request);
    }
    #[cfg(any(test, not(target_arch = "arm")))]
    {
        #[cfg(test)]
        let checkpoint = Some((|| super::tests::power::checkpoint("before-commit")) as fn());
        #[cfg(not(test))]
        let checkpoint = None;
        archive_backup::channel::handle(dir, request, checkpoint)
    }
    #[cfg(all(not(test), target_arch = "arm"))]
    match request {
        Request::Read
            if !dir
                .join("history.sqlite3")
                .try_exists()
                .map_err(|_| 500u16)? =>
        {
            Ok(Reply::Rows(Vec::new()))
        }
        _ => Err(503),
    }
}

pub(super) fn read(dir: &Path) -> Result<Vec<Quarter>, u16> {
    match request(dir, Request::Read)? {
        Reply::Rows(rows) => Ok(rows),
        _ => Err(500),
    }
}

pub(super) fn pending(dir: &Path) -> Result<Option<Vec<u8>>, u16> {
    match request(dir, Request::Pending)? {
        Reply::Pending(record) => Ok(record),
        _ => Err(500),
    }
}

pub(super) fn finish(dir: &Path, record: &[u8]) -> Result<(), u16> {
    match request(dir, Request::Finish(record.to_vec()))? {
        Reply::Finished => Ok(()),
        _ => Err(500),
    }
}

pub(super) fn merge_pending(dir: &Path, rows: &[Quarter], record: &[u8]) -> Result<usize, u16> {
    match request(
        dir,
        Request::Merge {
            rows: rows.to_vec(),
            record: record.to_vec(),
        },
    )? {
        Reply::Added(count) if count <= rows.len() => Ok(count),
        _ => Err(500),
    }
}

#[cfg(test)]
mod tests;
