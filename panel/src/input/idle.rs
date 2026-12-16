//! Idle waits for the Linux station and the host replay. Input is consumed
//! only by the existing event loop, including after a timeout or signal.
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use std::{
    io,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixDatagram,
    },
    time::Duration,
};

pub fn wait(touch: &impl AsFd, power: &impl AsFd, timeout: Duration) -> io::Result<()> {
    wait_with(touch, power, None, timeout)
}

/// Also return early when another thread calls [`Wake::notify`]. The caller
/// clears the wake-up before it looks for the work that caused it.
pub fn wait_with(
    touch: &impl AsFd,
    power: &impl AsFd,
    wake: Option<BorrowedFd<'_>>,
    timeout: Duration,
) -> io::Result<()> {
    if timeout.is_zero() {
        return Ok(());
    }
    let power = power.as_fd();
    let mut inputs = [
        PollFd::new(touch, PollFlags::IN),
        PollFd::new(&power, PollFlags::IN),
        PollFd::new(wake.as_ref().unwrap_or(&power), PollFlags::IN),
    ];
    let count = if wake.is_some() { 3 } else { 2 };
    let timeout = Timespec::try_from(timeout).map_err(|_| io::ErrorKind::InvalidInput)?;
    match poll(&mut inputs[..count], Some(&timeout)) {
        Ok(0) | Err(rustix::io::Errno::INTR) => Ok(()),
        Err(e) => Err(e.into()),
        // Only the input devices can fail closed. The wake socket keeps both
        // ends open, so it can never report a hang-up and spin this loop.
        Ok(_)
            if inputs[..2].iter().any(|fd| {
                fd.revents()
                    .intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL)
            }) =>
        {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        Ok(_) => Ok(()),
    }
}

/// A level-triggered wake-up for the idle wait, owned by one producer
/// subsystem. Repeated notifications before a clear are coalesced.
pub struct Wake {
    reader: UnixDatagram,
    writer: UnixDatagram,
}

impl Wake {
    pub fn new() -> io::Result<Self> {
        let (reader, writer) = UnixDatagram::pair()?;
        reader.set_nonblocking(true)?;
        writer.set_nonblocking(true)?;
        Ok(Self { reader, writer })
    }

    pub fn notify(&self) {
        // A full socket buffer already wakes the waiting loop.
        let _ = self.writer.send(&[1]);
    }

    pub fn clear(&self) {
        let mut buf = [0; 16];
        while self.reader.recv(&mut buf).is_ok() {}
    }
}

impl AsFd for Wake {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.reader.as_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::net::{UnixDatagram, UnixStream},
        time::Instant,
    };

    #[test]
    fn both_inputs_interrupt_idle_without_consuming_the_event() {
        let (touch, finger) = UnixDatagram::pair().unwrap();
        let (power, button) = UnixDatagram::pair().unwrap();
        for (writer, reader) in [(&finger, &touch), (&button, &power)] {
            writer.send(b"x").unwrap();
            let start = Instant::now();
            wait(&touch, &power, Duration::from_secs(2)).unwrap();
            assert!(start.elapsed() < Duration::from_secs(1));
            let mut data = [0];
            reader.set_nonblocking(true).unwrap();
            assert_eq!(reader.recv(&mut data).unwrap(), 1);
            assert_eq!(data, *b"x");
        }
    }

    #[test]
    fn idle_blocks_until_timeout_and_a_closed_device_cannot_spin() {
        let (touch, finger) = UnixStream::pair().unwrap();
        let (power, _button) = UnixStream::pair().unwrap();
        let start = Instant::now();
        wait(&touch, &power, Duration::from_millis(12)).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(10));
        drop(finger);
        assert_eq!(
            wait(&touch, &power, Duration::from_secs(1))
                .unwrap_err()
                .kind(),
            io::ErrorKind::BrokenPipe
        );
    }

    #[test]
    fn a_wake_interrupts_idle_until_it_is_cleared() {
        let (touch, _finger) = UnixStream::pair().unwrap();
        let (power, _button) = UnixStream::pair().unwrap();
        let wake = Wake::new().unwrap();
        let start = Instant::now();
        wait_with(
            &touch,
            &power,
            Some(wake.as_fd()),
            Duration::from_millis(12),
        )
        .unwrap();
        assert!(start.elapsed() >= Duration::from_millis(10));
        // Never blocks the producer, even far past the socket buffer.
        for _ in 0..10_000 {
            wake.notify();
        }
        for _ in 0..2 {
            let start = Instant::now();
            wait_with(&touch, &power, Some(wake.as_fd()), Duration::from_secs(2)).unwrap();
            assert!(start.elapsed() < Duration::from_secs(1));
        }
        wake.clear();
        let start = Instant::now();
        wait_with(
            &touch,
            &power,
            Some(wake.as_fd()),
            Duration::from_millis(12),
        )
        .unwrap();
        assert!(start.elapsed() >= Duration::from_millis(10));
    }
}
