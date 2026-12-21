//! Springs for components that move. They only hold numbers: the caller
//! passes the time and asks for the value to draw.
use std::time::Duration;

/// Offset from the target and speed after `t` seconds on a critically damped
/// spring: the fastest return that does not oscillate.
pub fn damped(offset: f32, speed: f32, rate: f32, t: f32) -> (f32, f32) {
    let k = speed + rate * offset;
    let decay = (-rate * t).exp();
    ((offset + k * t) * decay, (speed - rate * k * t) * decay)
}

/// A value on its way to a target. A new target keeps the position and the
/// speed, so a reversal turns around smoothly and does not overshoot.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    to: f32,
    offset: f32,
    speed: f32,
    start: Duration,
    /// The distance from the target that counts as arrived.
    rest: f32,
}

impl Default for Spring {
    fn default() -> Self {
        Self::at(0.)
    }
}

impl Spring {
    /// Half of the way takes 56 ms, the full way about 280 ms.
    const RATE: f32 = 30.;

    /// A selection or an opacity between 0 and 1, at rest. It stops less
    /// than a pixel away on the widest track.
    pub const fn at(to: f32) -> Self {
        Self {
            to,
            offset: 0.,
            speed: 0.,
            start: Duration::ZERO,
            rest: 0.002,
        }
    }

    /// A distance in pixels, at rest.
    pub const fn pixels(to: f32) -> Self {
        Self {
            rest: 0.5,
            ..Self::at(to)
        }
    }

    fn sample(self, now: Duration) -> (f32, f32) {
        let t = now.saturating_sub(self.start).as_secs_f32();
        damped(self.offset, self.speed, Self::RATE, t)
    }

    pub const fn target(self) -> f32 {
        self.to
    }

    pub fn moving(self, now: Duration) -> bool {
        let (offset, speed) = self.sample(now);
        offset.abs() > self.rest || speed.abs() > self.rest * Self::RATE
    }

    pub fn position(self, now: Duration) -> f32 {
        if self.moving(now) {
            self.to + self.sample(now).0
        } else {
            self.to
        }
    }

    /// Continue to another target from the current position and speed.
    pub fn retarget(self, to: f32, now: Duration) -> Self {
        let (offset, speed) = self.sample(now);
        Self {
            to,
            offset: self.to + offset - to,
            speed,
            start: now,
            ..self
        }
    }

    /// Move the current position by `by` and keep the target and the speed.
    pub fn displaced(self, by: f32, now: Duration) -> Self {
        let mut spring = self.retarget(self.to, now);
        spring.offset += by;
        spring
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_targets_and_displacements_keep_the_speed() {
        let ms = Duration::from_millis;
        let spring = Spring::at(0.).retarget(1., ms(0));
        let (offset, speed) = spring.sample(ms(60));
        let back = spring.retarget(0., ms(60)).sample(ms(60));
        assert!((back.0 - offset - 1.).abs() < 1e-5);
        assert_eq!(back.1, speed);
        let moved = spring.displaced(-0.25, ms(60)).sample(ms(60));
        assert_eq!(moved, (offset - 0.25, speed));
        assert!(!spring.moving(ms(300)));
        assert_eq!(spring.position(ms(300)), 1.);
    }
}
