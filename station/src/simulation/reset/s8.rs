//! Passive replay of the three CO2S8::restore reply windows. These synthetic
//! frames are never sent anywhere. All offsets are relative to confirmation.
use crate::sensors::s8::crc16;

const FIRST: u64 = 240_000;
const WAIT: u64 = 6_000;
const PAUSE: u64 = 6_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Result {
    Waiting,
    Timeout,
    Rejected,
    Accepted,
}

#[derive(Clone, Copy)]
enum Reply {
    Clear,
    Restore,
    Status,
}

impl Reply {
    // An unrelated, partial or damaged response leaves the deadline running.
    fn accepts(self, frame: &[u8]) -> Option<bool> {
        if crc16(frame) != 0 {
            return None;
        }
        match (self, frame) {
            (Self::Clear, [0xfe, 6, 0, 0, hi, lo, _, _]) => Some((*hi, *lo) == (0, 0)),
            (Self::Restore, [0xfe, 6, 0, 1, hi, lo, _, _]) => Some((*hi, *lo) == (0x7c, 6)),
            (Self::Status, [0xfe, 3, 2, _, lo, _, _]) => Some(lo & 0x20 != 0),
            _ => None,
        }
    }
}

type Event = (u64, &'static [u8]);
const CLEAR: Event = (240_100, &[0xfe, 6, 0, 0, 0, 0, 0x9d, 0xc5]);
const RESTORE: Event = (240_200, &[0xfe, 6, 0, 1, 0x7c, 6, 0x6c, 0xc7]);
const STATUS: Event = (246_300, &[0xfe, 3, 2, 0, 0x20, 0xad, 0x88]);

pub(super) const MISSING: &[Event] = &[CLEAR, RESTORE];
pub(super) const REFUSED: &[Event] = &[CLEAR, RESTORE, (246_300, &[0xfe, 3, 2, 0, 0, 0xac, 0x50])];
pub(super) const COMPLETE: &[Event] = &[CLEAR, RESTORE, STATUS];

pub(super) fn replay(elapsed: u64, events: &[Event]) -> Result {
    let mut start = FIRST;
    let mut phase = Reply::Clear;
    for &(at, frame) in events {
        if at > elapsed || at >= start + WAIT {
            break;
        }
        if at < start {
            continue;
        }
        match phase.accepts(frame) {
            None => continue,
            Some(false) => return Result::Rejected,
            Some(true) => match phase {
                Reply::Clear => {
                    phase = Reply::Restore;
                    start = at;
                }
                Reply::Restore => {
                    phase = Reply::Status;
                    start = at + PAUSE;
                }
                Reply::Status => return Result::Accepted,
            },
        }
    }
    if elapsed >= start + WAIT {
        Result::Timeout
    } else {
        Result::Waiting
    }
}

#[cfg(test)]
mod tests {
    use super::{Result::*, *};

    #[test]
    fn each_phase_has_its_own_timeout_and_last_reply_requires_a_pause() {
        for (events, deadline) in [
            (&COMPLETE[..0], 246_000),
            (&COMPLETE[..1], 246_100),
            (MISSING, 252_200),
        ] {
            assert_eq!(replay(deadline - 1, events), Waiting);
            assert_eq!(replay(deadline, events), Timeout);
        }
        let status_at = |at| replay(300_000, &[CLEAR, RESTORE, (at, STATUS.1)]);
        assert_eq!(status_at(246_199), Timeout);
        assert_eq!(status_at(246_200), Accepted);
        assert_eq!(status_at(252_199), Accepted);
        assert_eq!(status_at(252_200), Timeout);
        assert_eq!(replay(246_299, COMPLETE), Waiting);
        assert_eq!(replay(246_300, COMPLETE), Accepted);
    }

    #[test]
    fn bad_echo_and_missing_status_bit_fail_without_waiting_for_timeout() {
        assert_eq!(
            replay(240_100, &[(240_100, &[0xfe, 6, 0, 0, 0, 1, 0x5c, 5])]),
            Rejected
        );
        assert_eq!(
            replay(
                240_200,
                &[CLEAR, (240_200, &[0xfe, 6, 0, 1, 0x7c, 5, 0x2c, 0xc6])]
            ),
            Rejected
        );
        assert_eq!(replay(246_300, REFUSED), Rejected);
        assert_eq!(
            replay(
                246_300,
                &[
                    CLEAR,
                    RESTORE,
                    (246_300, &[0xfe, 3, 2, 0, 0x23, 0xed, 0x89])
                ]
            ),
            Accepted
        );
    }

    #[test]
    fn garbage_neither_advances_the_sequence_nor_renews_a_deadline() {
        let damaged: Event = (245_999, &[0xfe, 6, 0, 0, 0, 0, 0, 0]);
        assert_eq!(replay(246_000, &[RESTORE, damaged]), Timeout);
        assert_eq!(replay(246_000, &[(245_900, &CLEAR.1[..5])]), Timeout);
        assert_eq!(
            replay(300_000, &[CLEAR, RESTORE, (246_299, CLEAR.1), STATUS]),
            Accepted
        );
    }
}
