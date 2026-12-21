//! Convert the corrected display clock to civil time. The station keeps original UTC.
use super::{Clock, RULES, ZONES};
use jiff::{civil::DateTime, tz::AmbiguousOffset, Timestamp};
use time::{OffsetDateTime, PrimitiveDateTime, UtcOffset};

#[derive(Debug, PartialEq)]
pub(crate) enum Choice {
    Single(i64),
    Gap,
    Fold { first: i64, second: i64 },
}

fn civil(t: PrimitiveDateTime) -> Option<DateTime> {
    DateTime::new(
        t.year().try_into().ok()?,
        t.month() as i8,
        t.day() as i8,
        t.hour() as i8,
        t.minute() as i8,
        t.second() as i8,
        0,
    )
    .ok()
}

pub(super) fn minutes(zone: usize, unix: Option<i64>) -> i16 {
    unix.and_then(|s| Timestamp::from_second(s).ok())
        .map_or(ZONES[zone].2, |stamp| {
            (RULES[zone].to_offset(stamp).seconds() / 60) as i16
        })
}

impl Clock {
    pub fn offset_seconds(self, unix: i64) -> i32 {
        // Explicit fixed offsets are also used by previews without a named zone.
        if self.valid() {
            if let Ok(timestamp) = Timestamp::from_second(unix) {
                return RULES[self.zone as usize].to_offset(timestamp).seconds();
            }
        }
        i32::from(self.offset_min) * 60
    }

    pub fn seconds_since_midnight(self, unix: i64) -> u32 {
        (unix.rem_euclid(86400) + i64::from(self.offset_seconds(unix))).rem_euclid(86400) as u32
    }

    pub fn local(self, unix: i64) -> OffsetDateTime {
        Self::local_at_offset(unix, self.offset_seconds(unix))
    }

    pub(crate) fn local_at_offset(unix: i64, seconds: i32) -> OffsetDateTime {
        let offset = UtcOffset::from_whole_seconds(seconds).unwrap_or(UtcOffset::UTC);
        OffsetDateTime::from_unix_timestamp(unix)
            .ok()
            .and_then(|d| d.checked_to_offset(offset))
            .unwrap_or(OffsetDateTime::UNIX_EPOCH)
    }

    pub(crate) fn repeated(self, local: OffsetDateTime) -> bool {
        self.valid()
            && matches!(
                self.resolve(local.date().with_time(local.time())),
                Some(Choice::Fold { .. })
            )
    }

    pub(crate) fn resolve(self, t: PrimitiveDateTime) -> Option<Choice> {
        let zone = RULES.get(self.zone as usize)?;
        let instant = zone.to_ambiguous_timestamp(civil(t)?);
        Some(match instant.offset() {
            AmbiguousOffset::Gap { .. } => Choice::Gap,
            AmbiguousOffset::Fold { .. } => Choice::Fold {
                first: instant.earlier().ok()?.as_second(),
                second: instant.later().ok()?.as_second(),
            },
            _ => Choice::Single(instant.compatible().ok()?.as_second()),
        })
    }

    /// Thirty midnight boundaries and tomorrow's exclusive cutoff, all on the
    /// recorder's UTC timeline. The correction may move the displayed date by days.
    pub(crate) fn day_starts(self, utc: i64, correction: i64) -> Option<[i64; 31]> {
        if !self.valid() {
            return None;
        }
        let zone = &RULES[self.zone as usize];
        let today = self.local(utc.checked_add(correction)?).date();
        let mut starts = [0; 31];
        for (i, start) in starts.iter_mut().enumerate() {
            let date = time::Date::from_julian_day(today.to_julian_day() + i as i32 - 29).ok()?;
            // At a missing midnight take the first valid time, at a repeated midnight the first one.
            *start = zone
                .to_ambiguous_timestamp(civil(date.midnight())?)
                .compatible()
                .ok()?
                .as_second()
                .checked_sub(correction)?;
        }
        Some(starts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::{Date, Month};

    fn at(month: Month, day: u8, h: u8, m: u8) -> PrimitiveDateTime {
        Date::from_calendar_date(2026, month, day)
            .unwrap()
            .with_hms(h, m, 0)
            .unwrap()
    }

    #[test]
    fn hour_skipped_and_repeated_in_amsterdam_and_utc_boundaries_move() {
        let c = Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
        for (month, day, hours, before, after) in
            [(Month::March, 29, 23, 1, 3), (Month::October, 25, 25, 2, 2)]
        {
            let at = at(month, day, 1, 0).assume_utc().unix_timestamp();
            assert_eq!(c.local(at - 1).to_hms(), (before, 59, 59));
            assert_eq!(c.local(at).to_hms(), (after, 0, 0));
            let bounds = c.day_starts(at, 0).unwrap();
            assert_eq!(bounds[30] - bounds[29], hours * 3600);
            let corrected = c.day_starts(at - 86461, 86461).unwrap();
            assert_eq!(corrected, bounds.map(|instant| instant - 86461));
            let tomorrow = c.day_starts(bounds[30], 0).unwrap();
            assert_eq!(tomorrow[..30], bounds[1..]);
        }
        let missing = at(Month::March, 29, 2, 30);
        assert_eq!(c.resolve(missing), Some(Choice::Gap));
        let repeated = at(Month::October, 25, 2, 30);
        let Some(Choice::Fold { first, second }) = c.resolve(repeated) else {
            panic!()
        };
        assert_eq!(second - first, 3600);
        for s in [first, second] {
            assert_eq!(c.local(s).time(), repeated.time());
            assert!(c.repeated(c.local(s)));
        }
        assert!(!c.repeated(c.local(second + 3600)));
    }

    #[test]
    fn all_menu_zones_partition_local_days_including_midnight_transitions() {
        for (i, (name, _, _)) in ZONES.iter().enumerate() {
            let mut c = Clock::default();
            c.select(i);
            for month in 1..=12 {
                let utc = at(Month::try_from(month).unwrap(), 1, 12, 0)
                    .assume_utc()
                    .unix_timestamp();
                for correction in [0, -5401] {
                    let starts = c.day_starts(utc, correction).unwrap();
                    assert!((starts[29]..starts[30]).contains(&utc));
                    for start in starts {
                        let unix = start + correction;
                        let date = c.local(unix).date();
                        assert_eq!(
                            c.local(unix - 1).date().next_day(),
                            Some(date),
                            "{name} {date}"
                        );
                    }
                }
            }
        }
    }
}
