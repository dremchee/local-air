//! Decode only sensor reads from the three selected SnowApp workers.
//! strace 4.13 flags: -ttt -xx -y -s 96 -e trace=read
use crate::sensors::s8;

const PATHS: [&[u8]; 3] = [
    b"/dev/ttyS0",
    b"/sys/devices/2005e000.i2c/i2c-3/3-0044/temper_humidy",
    b"/sys/devices/2005e000.i2c/i2c-3/3-0058/iaq_measure",
];

pub(super) enum Input {
    Co2(s8::Reading),
    Climate(String),
    Voc(String),
    BadFrame,
}

pub(super) struct Trace {
    tids: [u32; 3],
    pending: [Option<u64>; 3],
    frame: Vec<u8>,
    last_byte: u64,
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() > 4 * 96 || !text.len().is_multiple_of(4) {
        return None;
    }
    text.as_bytes()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| {
            let digits = std::str::from_utf8(b.strip_prefix(b"\\x")?).ok()?;
            u8::from_str_radix(digits, 16).ok()
        })
        .collect()
}

fn millis(stamp: &str) -> Option<u64> {
    let (s, f) = stamp.split_once('.')?;
    if f.len() != 6 || !f.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u64>()
        .ok()?
        .checked_mul(1000)?
        .checked_add(f[..3].parse::<u64>().ok()?)
}

impl Trace {
    pub(super) fn new(tids: [u32; 3]) -> Self {
        Self {
            tids,
            pending: [None; 3],
            frame: Vec::with_capacity(13),
            last_byte: 0,
        }
    }

    pub(super) fn line(&mut self, line: &str) -> Option<(u64, Input)> {
        let (pid, rest) = line.strip_prefix("[pid ")?.split_once("] ")?;
        let tid = pid.trim().parse::<u32>().ok()?;
        let i = self.tids.iter().position(|v| *v == tid)?;
        let (stamp, call) = rest.trim_start().split_once(' ')?;
        let at = millis(stamp)?;
        let previous = self.pending[i].take();
        let data = if let Some(resume) = call.strip_prefix("<... read resumed>") {
            if at.checked_sub(previous?)? > 2000 {
                return None;
            }
            resume
        } else {
            let (_, rest) = call.strip_prefix("read(")?.split_once('<')?;
            let (path, data) = rest.split_once(">,")?;
            if unhex(path)? != PATHS[i] {
                return None;
            }
            if data.trim() == "<unfinished ...>" {
                self.pending[i] = Some(at);
                return None;
            }
            data
        };
        let (raw, tail) = data.trim_start().strip_prefix('"')?.split_once("\", ")?;
        let count = tail.split_once(") = ")?.1.trim().parse::<usize>().ok()?;
        let bytes = unhex(raw)?;
        if count == 0 || bytes.len() != count {
            return None;
        }
        let input = match i {
            0 => self.serial(at, &bytes)?,
            1 => Input::Climate(String::from_utf8(bytes).ok()?),
            _ => Input::Voc(String::from_utf8(bytes).ok()?),
        };
        Some((at, input))
    }

    fn serial(&mut self, at: u64, bytes: &[u8]) -> Option<Input> {
        if at.checked_sub(self.last_byte).is_none_or(|gap| gap > 150) {
            self.frame.clear();
        }
        self.last_byte = at;
        self.frame.extend_from_slice(bytes);
        let mut result = None;
        while !self.frame.is_empty() {
            if self.frame[0] != 0xfe {
                self.frame.remove(0);
                continue;
            }
            let Some(&function) = self.frame.get(1) else {
                break;
            };
            let len = match function {
                4 if self.frame.get(2).is_none_or(|&n| n == 8) => 13,
                0x84 => 5,
                _ => {
                    self.frame.remove(0);
                    continue;
                }
            };
            if self.frame.len() < len {
                break;
            }
            let reading = s8::Correction::default().reading(&self.frame[..len]);
            let consumed = if matches!(reading, Err(s8::Error::Checksum)) {
                1
            } else {
                len
            };
            self.frame.drain(..consumed);
            result = Some(reading.map(Input::Co2).unwrap_or(Input::BadFrame));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::frames::CO2;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("\\x{b:02x}")).collect()
    }

    #[test]
    fn interleaved_trace_reassembles_only_the_requested_path_and_thread() {
        let mut t = Trace::new([11, 22, 33]);
        let prefix = format!("[pid    11] 1797333688.830462 read(43<{}>, ", hex(PATHS[0]));
        assert!(t.line(&(prefix.clone() + " <unfinished ...>")).is_none());
        assert!(t
            .line("[pid    22] 1797333688.831200 <... read resumed> \"\\x01\", 4) = 1")
            .is_none());
        let resume = format!(
            "[pid    11] 1797333688.831567 <... read resumed> \"{}\", 512) = 3",
            hex(&CO2[..3])
        );
        assert!(t.line(&resume).is_none());
        let last = format!("{prefix}\"{}\", 512) = 10", hex(&CO2[3..])).replace("830462", "832111");
        assert!(t.line(&last.replace("11]", "22]")).is_none());
        match t.line(&last) {
            Some((1797333688832, Input::Co2(r))) => assert_eq!(r.ppm, 747.0),
            _ => panic!("missing S8 frame"),
        }
    }

    #[test]
    fn partial_or_corrupt_frames_do_not_become_samples() {
        let mut t = Trace::new([1, 2, 3]);
        assert!(t.serial(100, &CO2[..8]).is_none());
        assert!(t.serial(400, &CO2[8..]).is_none());
        let mut corrupt = CO2;
        corrupt[9] ^= 1;
        assert!(matches!(t.serial(800, &corrupt), Some(Input::BadFrame)));
        assert!(matches!(t.serial(900, &CO2), Some(Input::Co2(_))));
    }

    #[test]
    fn ignores_unrelated_or_truncated_data() {
        let mut t = Trace::new([1, 2, 3]);
        let line = format!(
            "[pid    3] 1797333688.831567 read(7<{}>, \"{}\", 16384) = 9",
            hex(PATHS[2]),
            hex(b"tvoc 500\n")
        );
        assert!(t.line(&line.replace("= 9", "= 8")).is_none());
        assert!(t
            .line(&line.replace(&hex(PATHS[2]), &hex(b"/other")))
            .is_none());
        assert!(matches!(t.line(&line), Some((_, Input::Voc(_)))));
    }
}
