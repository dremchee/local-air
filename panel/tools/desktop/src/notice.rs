//! Short messages over the window, like the ones of the web interface.
//! They tell what became of something the user started or what happened to the
//! monitor. The journal under Logs keeps the details.
use std::time::{Duration, Instant};

/// More of them push out the oldest one.
const LIMIT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Success,
    Info,
    Warning,
    Error,
}

impl Kind {
    /// How long it stays. An error waits until it is closed.
    fn time(self) -> Option<Duration> {
        match self {
            Self::Success => Some(Duration::from_secs(3)),
            Self::Info => Some(Duration::from_secs(4)),
            Self::Warning => Some(Duration::from_secs(6)),
            Self::Error => None,
        }
    }
}

/// What a notice is about. A newer one of a topic takes the place of the
/// older one, so a cable that is put back replaces the warning about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    Monitor,
    Build,
    Package,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Notice {
    pub topic: Topic,
    pub kind: Kind,
    pub text: String,
    left: Option<Duration>,
}

#[derive(Default)]
pub struct Notices {
    list: Vec<Notice>,
    ticked: Option<Instant>,
    changed: bool,
}

impl Notices {
    pub fn show(&mut self, topic: Topic, kind: Kind, text: impl Into<String>) {
        self.close(topic);
        if self.list.len() == LIMIT {
            self.list.remove(0);
        }
        self.list.push(Notice {
            topic,
            kind,
            text: text.into(),
            left: kind.time(),
        });
        self.changed = true;
    }

    /// True when there was one.
    pub fn close(&mut self, topic: Topic) -> bool {
        let before = self.list.len();
        self.list.retain(|notice| notice.topic != topic);
        let closed = self.list.len() < before;
        self.changed |= closed;
        closed
    }

    /// Oldest first.
    pub fn list(&self) -> &[Notice] {
        &self.list
    }

    /// Call often. The time stands still while the pointer is over a notice,
    /// `held`. True when the list changed since the last call.
    pub fn tick(&mut self, now: Instant, held: bool) -> bool {
        let passed = self.ticked.map_or(Duration::ZERO, |at| now - at);
        self.ticked = Some(now);
        if !held {
            let before = self.list.len();
            self.list.retain_mut(|notice| match &mut notice.left {
                Some(left) => {
                    *left = left.saturating_sub(passed);
                    !left.is_zero()
                }
                None => true,
            });
            self.changed |= self.list.len() < before;
        }
        std::mem::take(&mut self.changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_leaves_by_itself_and_an_error_waits() {
        let mut notices = Notices::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        notices.tick(at(0), false);
        notices.show(Topic::Monitor, Kind::Success, "Connected");
        notices.show(Topic::Build, Kind::Error, "Failed");
        assert!(notices.tick(at(2), false));
        assert!(!notices.tick(at(2), false));
        // The pointer keeps it.
        assert!(!notices.tick(at(60), true));
        assert_eq!(notices.list().len(), 2);
        assert!(notices.tick(at(61), false));
        assert_eq!(notices.list()[0].topic, Topic::Build);
        assert!(!notices.tick(at(600), false));
        assert!(notices.close(Topic::Build));
        assert!(notices.tick(at(600), false));
    }

    #[test]
    fn a_newer_notice_replaces_the_one_of_its_topic() {
        let mut notices = Notices::default();
        notices.show(Topic::Monitor, Kind::Warning, "Lost");
        notices.show(Topic::Monitor, Kind::Success, "Connected");
        assert_eq!(notices.list().len(), 1);
        assert_eq!(notices.list()[0].text, "Connected");
        for topic in [Topic::Build, Topic::Package, Topic::Remove] {
            notices.show(topic, Kind::Info, "More");
        }
        assert_eq!(notices.list().len(), LIMIT);
        assert_eq!(notices.list()[0].topic, Topic::Build);
    }
}
