//! Idle waits for the Linux station and the host replay. Input is consumed
//! only by the existing event loop, including after a timeout or signal.
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use std::{io, os::fd::AsFd, time::Duration};

pub fn wait(touch: &impl AsFd, power: &impl AsFd, timeout: Duration) -> io::Result<()> {
    if timeout.is_zero() {
        return Ok(());
    }
    let mut inputs = [
        PollFd::new(touch, PollFlags::IN),
        PollFd::new(power, PollFlags::IN),
    ];
    let timeout = Timespec::try_from(timeout).map_err(|_| io::ErrorKind::InvalidInput)?;
    match poll(&mut inputs, Some(&timeout)) {
        Ok(0) | Err(rustix::io::Errno::INTR) => Ok(()),
        Err(e) => Err(e.into()),
        Ok(_)
            if inputs.iter().any(|fd| {
                fd.revents()
                    .intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL)
            }) =>
        {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        Ok(_) => Ok(()),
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
}
