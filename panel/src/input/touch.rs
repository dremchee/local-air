//! Single primary contact from the CGS1 fts_ts type B event stream.
use egui::{pos2, Pos2};
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Down(Pos2),
    Move(Pos2),
    Up(Pos2),
    Cancel,
}
impl Pointer {
    pub fn button(x: f32, y: f32, down: bool) -> Self {
        if down {
            Self::Down(pos2(x, y))
        } else {
            Self::Up(pos2(x, y))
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
pub struct Touch {
    slot: i32,
    active: bool,
    pressed: bool,
    x: i32,
    y: i32,
    changed: bool,
    dropped: bool,
}

impl Touch {
    pub fn event(&mut self, kind: u16, code: u16, value: i32) -> Option<Pointer> {
        match (kind, code) {
            (0, 3) => {
                // SYN_DROPPED. Cancel outside the window, ignore partial frames.
                // The kernel resends only values that change and ABS_MT_SLOT
                // only on a slot switch, so keep the last slot and position.
                let pressed = self.pressed;
                *self = Self {
                    dropped: true,
                    slot: self.slot,
                    x: self.x,
                    y: self.y,
                    ..Self::default()
                };
                return pressed.then_some(Pointer::Cancel);
            }
            (0, 0) if self.dropped => self.dropped = false,
            _ if self.dropped => (),
            (3, 47) => self.slot = value, // ABS_MT_SLOT
            (3, 57) if self.slot == 0 => self.active = value >= 0, // ABS_MT_TRACKING_ID
            (3, 53) if self.slot == 0 => {
                self.x = value;
                self.changed = true;
            }
            (3, 54) if self.slot == 0 => {
                self.y = value;
                self.changed = true;
            }
            (0, 0) => {
                // SYN_REPORT
                let position = pos2(self.x.clamp(0, 719) as f32, self.y.clamp(0, 719) as f32);

                let e = match (self.pressed, self.active) {
                    (false, true) => Some(Pointer::Down(position)),
                    (true, true) if self.changed => Some(Pointer::Move(position)),
                    (true, false) => Some(Pointer::Up(position)),
                    _ => None,
                };
                self.pressed = self.active;
                self.changed = false;
                return e;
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
            matches!(t.event(0,0,0),Some(Pointer::Down(position)) if position==pos2(719.,110.))
        );
        t.event(3, 57, -1);
        assert!(t.event(0, 0, 0).is_none());
        t.event(3, 47, 0);
        t.event(3, 53, 33);
        assert!(matches!(t.event(0,0,0),Some(Pointer::Move(position)) if position==pos2(33.,110.)));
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
            matches!(t.event(0, 0, 0), Some(Pointer::Down(position)) if position == pos2(310., 500.))
        );
    }
}
