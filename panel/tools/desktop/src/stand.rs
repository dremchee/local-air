//! The Mac only forwards input and presents the container's complete BGRA frames.
use air_display::{touch::Pointer, Pixel, Result, SIDE};
use std::{
    io::{Read, Write},
    process::{ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

pub struct Stand {
    input: ChildStdin,
    frames: Receiver<Vec<Pixel>>,
    pub pixels: Vec<Pixel>,
}

impl Stand {
    pub fn connect(id: &str) -> Result<Self> {
        if id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("expected Docker container ID".into());
        }
        let mut child = Command::new("docker")
            .args(["exec", "-i", id, "/app/stand"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take().unwrap();
        let mut out = child.stdout.take().unwrap();
        let (send, frames) = mpsc::sync_channel(1);
        thread::spawn(move || {
            loop {
                let mut frame = vec![[0; 4]; SIDE * SIDE];
                if out.read_exact(frame.as_flattened_mut()).is_err() || send.send(frame).is_err() {
                    break;
                }
            }
            drop(out);
            let _ = child.wait();
        });
        Ok(Self {
            input,
            frames,
            pixels: vec![[0; 4]; SIDE * SIDE],
        })
    }

    pub fn poll(&mut self) -> Result<bool> {
        match self.frames.try_recv() {
            Ok(frame) => {
                self.pixels = frame;
                Ok(true)
            }
            Err(TryRecvError::Empty) => Ok(false),
            Err(TryRecvError::Disconnected) => Err("virtual LCD disconnected".into()),
        }
    }

    pub fn key(&mut self, command: &str) -> std::io::Result<()> {
        writeln!(self.input, "{command}")
    }

    pub fn pointer(&mut self, event: Pointer) -> std::io::Result<()> {
        let (name, p) = match event {
            Pointer::Down(p) => ("down", p),
            Pointer::Up(p) => ("up", p),
            Pointer::Move(p) => ("move", p),
            Pointer::Cancel => return self.key("cancel"),
        };
        writeln!(self.input, "{name} {} {}", p.x, p.y)
    }
}

#[test]
#[ignore = "requires make stand-check"]
fn replay_lcd() -> Result<()> {
    use std::time::Duration;
    let mut lcd = Stand::connect(&std::env::var("CGS1_STAND_ID")?)?;
    let first = lcd.frames.recv_timeout(Duration::from_secs(20))?;
    assert!(first.iter().any(|p| p[0] != 0));
    lcd.key("flip")?;
    // Allow a sensor refresh already in transit. A new clock face changes
    // substantially more pixels than an updated measurement on the home page.
    for _ in 0..5 {
        let next = lcd.frames.recv_timeout(Duration::from_secs(10))?;
        let changed = next.iter().zip(&first).filter(|(a, b)| a != b).count();
        if changed > SIDE * SIDE / 4 {
            return Ok(());
        }
    }
    Err("the clock shortcut did not change the LCD".into())
}
