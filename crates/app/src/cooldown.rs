//! Per-channel cooldown against repeated identical links and names.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use wowbot_domain::{EntityRef, NameQuery};

/// What a reply was about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Topic {
    /// One entity, however it was asked for.
    Entity(EntityRef),
    /// A choice offered for a name.
    Search(NameQuery),
}

/// Remembers what was posted in which channel, and when.
#[derive(Debug, Default)]
pub struct Cooldown {
    seen: HashMap<(u64, Topic), Instant>,
}

impl Cooldown {
    /// How long the same topic stays quiet in the same channel.
    pub const WINDOW: Duration = Duration::from_secs(30);
    const PRUNE_ABOVE: usize = 1024;

    /// Whether `topic` may be posted in `channel` at `now`.
    #[must_use]
    pub fn allows(&self, channel: u64, topic: &Topic, now: Instant) -> bool {
        self.seen
            .get(&(channel, topic.clone()))
            .is_none_or(|&at| now.saturating_duration_since(at) >= Self::WINDOW)
    }

    /// Notes that `topic` was posted in `channel` at `now`.
    pub fn record(&mut self, channel: u64, topic: Topic, now: Instant) {
        self.seen.insert((channel, topic), now);
        if self.seen.len() > Self::PRUNE_ABOVE {
            self.seen
                .retain(|_, &mut at| now.saturating_duration_since(at) < Self::WINDOW);
        }
    }

    /// Entries held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.seen.len()
    }

    /// Whether nothing is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use wowbot_domain::{EntityRef, ItemId};

    #[test]
    fn allows_again_after_the_window_and_per_channel() {
        let t0 = Instant::now();
        let e = Topic::Entity(EntityRef::Item(ItemId::new(1)));
        let mut c = Cooldown::default();
        assert!(c.allows(1, &e, t0));
        c.record(1, e.clone(), t0);
        assert!(!c.allows(1, &e, t0 + Duration::from_secs(29)));
        assert!(c.allows(2, &e, t0));
        assert!(c.allows(1, &e, t0 + Cooldown::WINDOW + Duration::from_secs(1)));
    }

    #[test]
    fn prunes_expired_entries_when_large() {
        let t0 = Instant::now();
        let mut c = Cooldown::default();
        for id in 1..=1100 {
            c.record(1, Topic::Entity(EntityRef::Item(ItemId::new(id))), t0);
        }
        c.record(
            2,
            Topic::Entity(EntityRef::Item(ItemId::new(1))),
            t0 + Duration::from_secs(60),
        );
        assert_eq!(c.len(), 1);
    }
}
