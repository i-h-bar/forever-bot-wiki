//! Per-channel cooldown against repeated identical links.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use wowbot_domain::EntityRef;

/// Remembers which entities were expanded in which channel, and when.
#[derive(Debug, Default)]
pub struct Cooldown {
    seen: HashMap<(u64, EntityRef), Instant>,
}

impl Cooldown {
    /// How long the same entity stays quiet in the same channel.
    pub const WINDOW: Duration = Duration::from_secs(30);
    const PRUNE_ABOVE: usize = 1024;

    /// Whether `entity` may be expanded in `channel` at `now`.
    #[must_use]
    pub fn allows(&self, channel: u64, entity: EntityRef, now: Instant) -> bool {
        self.seen
            .get(&(channel, entity))
            .is_none_or(|&at| now.saturating_duration_since(at) >= Self::WINDOW)
    }

    /// Notes that `entity` was expanded in `channel` at `now`.
    pub fn record(&mut self, channel: u64, entity: EntityRef, now: Instant) {
        self.seen.insert((channel, entity), now);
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
        let e = EntityRef::Item(ItemId::new(1));
        let mut c = Cooldown::default();
        assert!(c.allows(1, e, t0));
        c.record(1, e, t0);
        assert!(!c.allows(1, e, t0 + Duration::from_secs(29)));
        assert!(c.allows(2, e, t0));
        assert!(c.allows(1, e, t0 + Cooldown::WINDOW + Duration::from_secs(1)));
    }

    #[test]
    fn prunes_expired_entries_when_large() {
        let t0 = Instant::now();
        let mut c = Cooldown::default();
        for id in 1..=1100 {
            c.record(1, EntityRef::Item(ItemId::new(id)), t0);
        }
        c.record(
            2,
            EntityRef::Item(ItemId::new(1)),
            t0 + Duration::from_secs(60),
        );
        assert_eq!(c.len(), 1);
    }
}
