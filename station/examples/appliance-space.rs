//! Read-only storage check. The CGS1 BusyBox df does not implement -i.
fn main() -> std::io::Result<()> {
    let v = rustix::fs::statvfs("/data")?;
    println!(
        "free_kib={} free_inodes={} total_inodes={}",
        v.f_bavail * v.f_frsize / 1024,
        v.f_favail,
        v.f_files
    );
    Ok(())
}
