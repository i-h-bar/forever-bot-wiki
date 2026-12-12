//! Money in copper.

/// An amount of money in copper (100 copper = 1 silver, 100 silver = 1 gold).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Money(pub u64);

impl Money {
    /// The amount in copper.
    #[must_use]
    pub const fn copper(self) -> u64 {
        self.0
    }
}
