//! Date, clock and night schedule use the same five-row tumbler.
use super::{Draft, Editor, Field, WHEEL_STEP};
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) struct WheelSnap {
    start: Duration,
    duration: Duration,
    from: f32,
    to: f32,
    // Project every frame from the same date. Passing through February
    // must not truncate January 31 if the wheel comes to rest in March.
    origin: Draft,
    field: Field,
    pub(super) kinetic: bool,
}

fn steps(origin: Draft, field: Field, distance: f32) -> i32 {
    let rows = (distance / WHEEL_STEP).round() as i32;
    if field == Field::Period {
        let period = i32::from(origin.hour / 12);
        rows.clamp(-period, 1 - period)
    } else {
        rows
    }
}

impl Editor {
    pub(super) fn position(&mut self, origin: Draft, field: Field, distance: f32) {
        let rows = steps(origin, field, distance);
        self.draft = origin.shifted(field, rows);
        self.wheel = Some(field);
        self.shift = (rows as f32 * WHEEL_STEP - distance).clamp(-168., 168.);
    }

    pub(super) fn tap_wheel(&mut self, origin: Draft, field: Field, distance: f32, now: Duration) {
        let target = steps(origin, field, distance) as f32 * WHEEL_STEP;
        self.position(origin, field, target);
        self.shift = target;
        self.release_wheel(origin, field, target, 0., now);
    }

    pub(super) fn release_wheel(
        &mut self,
        origin: Draft,
        field: Field,
        distance: f32,
        speed: f32,
        now: Duration,
    ) {
        // Use the same velocity estimate as scrolling lists, with higher
        // friction for short selectors. AM/PM has hard limits at both ends.
        let speed = if speed.abs() >= 420. && !now.is_zero() && field != Field::Period {
            speed.clamp(-2700., 2700.)
        } else {
            0.
        };
        let projected = distance + speed * speed.abs() / (2. * 6400.);
        let rows = steps(origin, field, projected);
        let to = rows as f32 * WHEEL_STEP;
        let kinetic = rows != steps(origin, field, distance);
        if now.is_zero() || (!kinetic && self.shift == 0.) {
            self.stop();
            return;
        }
        let seconds = if kinetic {
            (2. * (to - distance).abs() / speed.abs()).clamp(0.13, 0.46)
        } else {
            0.18
        };
        self.snap = Some(WheelSnap {
            start: now,
            duration: Duration::from_secs_f32(seconds),
            from: if kinetic { distance } else { to - self.shift },
            to,
            origin,
            field,
            kinetic,
        });
    }

    pub(super) fn tick_wheel(&mut self, now: Duration) -> bool {
        let Some(snap) = self.snap else {
            return false;
        };
        let elapsed = now.saturating_sub(snap.start);
        let t = (elapsed.as_secs_f32() / snap.duration.as_secs_f32()).min(1.);
        if snap.kinetic {
            let distance = snap.to + (snap.from - snap.to) * (1. - t).powi(2);
            self.position(snap.origin, snap.field, distance);
        } else {
            self.shift = (snap.to - snap.from).clamp(-168., 168.) * (1. - t).powi(3);
        }
        if elapsed >= snap.duration {
            self.stop();
        }
        true
    }
}
