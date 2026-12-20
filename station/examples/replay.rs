//! Feed one binary IR1..IR4 response per 13 bytes. No network or sensor access.
use std::io::{self, Read, Write};
use std::time::Duration;

fn main() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut frame = [0; 13];
    let mut n = 0u64;
    let mut sum = 0u64;
    while input.read(&mut frame[..1])? != 0 {
        input.read_exact(&mut frame[1..])?;
        let raw = air_service::s8::decode(&frame)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("frame {n}: {e:?}")))?;
        sum += u64::from(raw);
        n += 1;
    }
    println!("{n} {sum}");
    io::stdout().flush()?;
    if std::env::args().nth(1).as_deref() == Some("--hold") {
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok(())
}
