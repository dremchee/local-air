//! Synchronized primary and secondary contacts from the CGS1 fts_ts type B stream.
use super::geometry::{point, Point};
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Down(Point),
    Move(Point),
    Up(Point),
    Cancel,
}
impl Pointer {
    pub fn button(x: f32, y: f32, down: bool) -> Self {
        if down {
            Self::Down(point(x, y))
        } else {
            Self::Up(point(x, y))
        }
    }
}

#[cfg(target_os = "linux")]
pub fn input() -> crate::Result<evdev::raw_stream::RawDevice> {
    use evdev::{raw_stream::RawDevice, AbsoluteAxisCode as Axis};
    use std::{fs, os::unix::fs::OpenOptionsExt};
    let f = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/dev/input/event0")?;
    let raw = RawDevice::from_fd(f.into())?;
    let axes = raw.get_absinfo()?.collect::<Vec<_>>();
    for axis in [Axis::ABS_MT_POSITION_X, Axis::ABS_MT_POSITION_Y] {
        if !axes
            .iter()
            .any(|(a, i)| *a == axis && i.minimum() == 0 && i.maximum() == 720)
        {
            return Err("unexpected touch coordinates".into());
        }
    }
    if raw.name() != Some("fts_ts") || !axes.iter().any(|(a, _)| *a == Axis::ABS_MT_SLOT) {
        return Err("unexpected touch device".into());
    }
    Ok(raw)
}

#[derive(Default)]
struct Contact {
    active: bool,
    position: Point,
    changed: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub primary: Option<Pointer>,
    pub pair: Option<[Point; 2]>,
}

#[derive(Default)]
pub struct Touch {
    slot: i32,
    contacts: [Contact; 2],
    pressed: bool,
    paired: bool,
    dropped: bool,
}

impl Touch {
    /// Single-pointer consumers such as the host replay ignore secondary input.
    pub fn event(&mut self, kind: u16, code: u16, value: i32) -> Option<Pointer> {
        self.frame(kind, code, value)?.primary
    }

    pub fn frame(&mut self, kind: u16, code: u16, value: i32) -> Option<Frame> {
        match (kind, code) {
            (0, 3) => {
                // SYN_DROPPED. Preserve each cached axis and the current slot.
                // The driver only sends coordinates that changed.
                let cancel = self.pressed || self.paired;
                for c in &mut self.contacts {
                    c.active = false;
                    c.changed = false;
                }
                self.pressed = false;
                self.paired = false;
                self.dropped = true;
                return cancel.then_some(Frame {
                    primary: Some(Pointer::Cancel),
                    pair: None,
                });
            }
            (0, 0) if self.dropped => self.dropped = false,
            _ if self.dropped => (),
            (3, 47) => self.slot = value, // ABS_MT_SLOT
            (3, _) => {
                let c = self.contacts.get_mut(self.slot as usize)?;
                match code {
                    57 => c.active = value >= 0, // ABS_MT_TRACKING_ID
                    53 => c.position.x = value.clamp(0, 719) as f32,
                    54 => c.position.y = value.clamp(0, 719) as f32,
                    _ => return None,
                }
                c.changed = true;
            }
            (0, 0) => {
                // SYN_REPORT. Either finger can move independently.
                let [a, b] = &mut self.contacts;
                let primary = match (self.pressed, a.active) {
                    (false, true) => Some(Pointer::Down(a.position)),
                    (true, true) if a.changed => Some(Pointer::Move(a.position)),
                    (true, false) => Some(Pointer::Up(a.position)),
                    _ => None,
                };
                let pair = (a.active && b.active).then_some([a.position, b.position]);
                let report = primary.is_some()
                    || self.paired != pair.is_some()
                    || (pair.is_some() && b.changed);
                self.pressed = a.active;
                self.paired = pair.is_some();
                a.changed = false;
                b.changed = false;
                return report.then_some(Frame { primary, pair });
            }
            _ => (),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synchronizes_frames_and_ignores_other_contacts() {
        let mut t = Touch::default();
        for (code, v) in [(57, 4), (53, 720), (54, 110), (47, 1), (57, 6), (53, 41)] {
            assert!(t.event(3, code, v).is_none());
        }
        assert!(
            matches!(t.event(0,0,0),Some(Pointer::Down(position)) if position==point(719.,110.))
        );
        t.event(3, 57, -1);
        assert!(t.event(0, 0, 0).is_none());
        t.event(3, 47, 0);
        t.event(3, 53, 33);
        assert!(
            matches!(t.event(0,0,0),Some(Pointer::Move(position)) if position==point(33.,110.))
        );
        assert!(matches!(t.event(0, 3, 0), Some(Pointer::Cancel)));
        t.event(3, 57, 2);
        assert!(t.event(0, 0, 0).is_none());
        assert!(t.event(0, 0, 0).is_none());
    }

    #[test]
    fn keeps_slot_and_unchanged_axis_across_a_dropped_buffer() {
        let mut t = Touch::default();
        for (code, v) in [(57, 4), (53, 300), (54, 500)] {
            t.event(3, code, v);
        }
        assert!(matches!(t.event(0, 0, 0), Some(Pointer::Down(_))));
        t.event(3, 57, -1);
        assert!(matches!(t.event(0, 0, 0), Some(Pointer::Up(_))));
        // The second finger is current in the kernel when events are lost.
        t.event(3, 47, 1);
        assert!(t.event(0, 3, 0).is_none());
        t.event(0, 0, 0);
        t.event(3, 57, 9);
        t.event(3, 53, 20);
        assert!(t.event(0, 0, 0).is_none());
        // Back on slot 0 the kernel omits Y, which did not change.
        t.event(3, 47, 0);
        t.event(3, 57, 10);
        t.event(3, 53, 310);
        assert!(
            matches!(t.event(0, 0, 0), Some(Pointer::Down(position)) if position == point(310., 500.))
        );
    }
}
