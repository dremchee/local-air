//! Single-owner serial transport. The caller supplies an idle, powered port.
//! Only the Modbus read command is sent. No reset, calibration or power control.
use super::{
    pm25,
    s8::{self, Correction, Reading, READ_STATUS_AND_CO2},
};
use rustix::{
    event::{poll, PollFd, PollFlags, Timespec},
    fs::{fcntl_getfl, fcntl_setfl, flock, FlockOperation, OFlags},
    termios::{
        self, ControlModes, InputModes, OptionalActions, QueueSelector, SpecialCodeIndex, Termios,
    },
};
use std::fs::File;
use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub enum Error {
    Port(io::Error),
    Protocol(s8::Error),
    Particle(pm25::Error),
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Port(error)
    }
}

struct Port {
    port: File,
    previous: Termios,
}

impl Port {
    /// The caller must ensure that no other process already owns the tty.
    /// TIOCEXCL only prevents subsequent unprivileged opens.
    fn new(port: File) -> io::Result<Self> {
        flock(&port, FlockOperation::NonBlockingLockExclusive)?;
        let previous = termios::tcgetattr(&port)?;
        let mut settings = previous.clone();
        settings.make_raw();
        settings.set_speed(9600)?;
        settings
            .control_modes
            .remove(ControlModes::CSTOPB | ControlModes::CRTSCTS);
        settings
            .control_modes
            .insert(ControlModes::CLOCAL | ControlModes::CREAD);
        settings
            .input_modes
            .remove(InputModes::IXOFF | InputModes::IXANY);
        settings.special_codes[SpecialCodeIndex::VMIN] = 1;
        settings.special_codes[SpecialCodeIndex::VTIME] = 0;
        fcntl_setfl(&port, fcntl_getfl(&port)? | OFlags::NONBLOCK)?;
        termios::ioctl_tiocexcl(&port)?;
        let sensor = Self { port, previous };
        termios::tcsetattr(&sensor.port, OptionalActions::Now, &settings)?;
        Ok(sensor)
    }

    fn byte(&mut self, end: Instant) -> io::Result<u8> {
        loop {
            wait(&self.port, PollFlags::IN, end)?;
            let mut buf = [0];
            match self.port.read(&mut buf) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => return Ok(buf[0]),
                Err(e) if retry_io(&e) => continue,
                Err(e) => return Err(e),
            }
        }
    }

    fn header(&mut self, first: u8, seconds: &[u8], end: Instant) -> io::Result<u8> {
        let mut matched = false;
        loop {
            let b = self.byte(end)?;
            if matched && seconds.contains(&b) {
                return Ok(b);
            }
            matched = b == first;
        }
    }

    fn fill(&mut self, mut buf: &mut [u8], end: Instant) -> io::Result<()> {
        while !buf.is_empty() {
            wait(&self.port, PollFlags::IN, end)?;
            match self.port.read(buf) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => buf = &mut buf[n..],
                Err(e) if retry_io(&e) => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

pub struct Co2 {
    serial: Port,
    correction: Correction,
}

impl Co2 {
    /// Only pass an exclusively owned S8 port after the vendor service has stopped.
    pub fn new(port: File, correction: Correction) -> io::Result<Self> {
        Ok(Self {
            serial: Port::new(port)?,
            correction,
        })
    }

    /// Perform one transaction. The caller schedules the next poll.
    pub fn sample(&mut self) -> Result<Reading, Error> {
        self.sample_with_timeout(TIMEOUT)
    }

    pub fn sample_with_timeout(&mut self, timeout: Duration) -> Result<Reading, Error> {
        let end = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        termios::tcflush(&self.serial.port, QueueSelector::IFlush).map_err(io::Error::from)?;
        let mut request = &READ_STATUS_AND_CO2[..];
        while !request.is_empty() {
            wait(&self.serial.port, PollFlags::OUT, end)?;
            match self.serial.port.write(request) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero).into()),
                Ok(n) => request = &request[n..],
                Err(e) if retry_io(&e) => continue,
                Err(e) => return Err(e.into()),
            }
        }

        let mut frame = [0; 13];
        frame[0] = 0xfe;
        frame[1] = self.serial.header(0xfe, &[4, 0x84], end)?;
        frame[2] = self.serial.byte(end)?;
        if frame[1] == 4 && frame[2] != 8 {
            return Err(Error::Protocol(s8::Error::Frame));
        }
        let len = if frame[1] == 4 { 13 } else { 5 };
        self.serial.fill(&mut frame[3..len], end)?;
        self.correction
            .reading(&frame[..len])
            .map_err(Error::Protocol)
    }
}

/// Receives continuous frames. This transport never sends a request.
pub struct Particles {
    serial: Port,
    calibration: pm25::Calibration,
}

impl Particles {
    pub fn new(port: File) -> io::Result<Self> {
        Self::with_calibration(port, pm25::Calibration::default())
    }

    pub fn with_calibration(port: File, calibration: pm25::Calibration) -> io::Result<Self> {
        Ok(Self {
            serial: Port::new(port)?,
            calibration,
        })
    }

    pub fn sample(&mut self) -> Result<pm25::Reading, Error> {
        let end = Instant::now() + TIMEOUT;
        let mut frame = [0; pm25::FRAME_LEN];
        self.serial
            .header(pm25::HEADER[0], &pm25::HEADER[1..], end)?;
        frame[..2].copy_from_slice(&pm25::HEADER);
        self.serial.fill(&mut frame[2..], end)?;
        self.calibration.decode(&frame).map_err(Error::Particle)
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        let _ = termios::tcsetattr(&self.port, OptionalActions::Now, &self.previous);
        let _ = termios::ioctl_tiocnxcl(&self.port);
    }
}

fn retry_io(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
    )
}

fn wait(port: &File, flags: PollFlags, deadline: Instant) -> io::Result<()> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let timeout = Timespec::try_from(remaining).map_err(|_| io::ErrorKind::InvalidInput)?;
        let mut fds = [PollFd::new(port, flags)];
        match poll(&mut fds, Some(&timeout)) {
            Err(rustix::io::Errno::INTR) | Ok(0) => continue,
            Err(e) => return Err(e.into()),
            Ok(_) if fds[0].revents().contains(flags) => return Ok(()),
            Ok(_) => return Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
}
