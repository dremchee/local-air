//! City time controls the forecast calendar, independently of the LCD clock.
use crate::{
    datetime::{Clock, ZONES},
    location::Selection,
};
use jiff::{tz::TimeZone, Timestamp};
use std::cell::RefCell;

pub(super) enum ForecastClock {
    Device(Clock),
    City(&'static str, TimeZone),
}

impl ForecastClock {
    pub(super) fn for_city(city: Selection) -> Option<Self> {
        let key = city.key()?;
        if let Some(index) = ZONES.iter().position(|z| z.0 == key) {
            let mut clock = Clock::default();
            clock.select(index);
            return Some(Self::Device(clock));
        }
        // Parse only the selected city's rules. Keep one entry across frames
        // instead of growing a cache with every place the user visits.
        thread_local! {
            static LAST: RefCell<Option<(&'static str, TimeZone)>> = const { RefCell::new(None) };
        }
        LAST.with_borrow_mut(|last| {
            if let Some((name, zone)) = last {
                if *name == key {
                    return Some(Self::City(key, zone.clone()));
                }
            }
            let (_, bytes) = jiff_tzdb::get(key)?;
            let zone = TimeZone::tzif(key, bytes).ok()?;
            *last = Some((key, zone.clone()));
            Some(Self::City(key, zone))
        })
    }

    pub(super) fn key(&self) -> &'static str {
        match self {
            Self::Device(clock) => ZONES.get(clock.zone as usize).map_or("", |zone| zone.0),
            Self::City(name, _) => name,
        }
    }

    pub(super) fn local(&self, unix: i64) -> time::OffsetDateTime {
        match self {
            Self::Device(clock) => clock.local(unix),
            Self::City(_, zone) => {
                let Ok(stamp) = Timestamp::from_second(unix) else {
                    return time::OffsetDateTime::UNIX_EPOCH;
                };
                Clock::local_at_offset(unix, zone.to_offset(stamp).seconds())
            }
        }
    }
}

#[test]
fn every_geographic_key_can_be_restored_and_used_offline() {
    let mut checked = 0;
    for name in jiff_tzdb::available() {
        let Some(city) = Selection::named(name, 1, "Example") else {
            continue;
        };
        let encoded = serde_json::to_string(&city).unwrap();
        assert_eq!(serde_json::from_str::<Selection>(&encoded).unwrap(), city);
        let clock = ForecastClock::for_city(city).unwrap();
        assert_eq!(clock.key(), name);
        for utc in [1_767_225_600, 1_782_864_000] {
            assert_eq!(clock.local(utc).unix_timestamp(), utc);
        }
        checked += 1;
    }
    assert!(
        checked > 400,
        "unexpectedly short geographic list: {checked}"
    );
    println!("validated {checked} geographic time zone keys");
}
