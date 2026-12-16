use anyhow::{bail, ensure, Context, Result};
use std::{
    io::Read,
    process::{Child, Command, Output, Stdio},
    thread::{self, sleep},
    time::{Duration, Instant},
};

pub struct Worker(pub Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Worker {
    pub fn wait(&mut self, seconds: u64) -> Result<std::process::ExitStatus> {
        let until = Instant::now() + Duration::from_secs(seconds);
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            ensure!(Instant::now() < until, "timeout after {seconds}s");
            sleep(Duration::from_millis(12));
        }
    }
}
fn collect(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<std::io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut data = Vec::new();
        pipe.read_to_end(&mut data)?;
        Ok(data)
    })
}
pub fn output(c: &mut Command, seconds: u64) -> Result<Output> {
    let mut child = Worker(
        c.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("starting {:?}", c.get_program()))?,
    );
    let out = collect(child.0.stdout.take().unwrap());
    let err = collect(child.0.stderr.take().unwrap());
    let status = child.wait(seconds)?;
    Ok(Output {
        status,
        stdout: out.join().unwrap()?,
        stderr: err.join().unwrap()?,
    })
}
pub fn checked(c: &mut Command, seconds: u64) -> Result<String> {
    let out = output(c, seconds)?;
    if !out.status.success() {
        bail!(
            "{:?} {}: {}",
            c.get_program(),
            out.status,
            String::from_utf8_lossy(&out.stderr)
        )
    }
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
