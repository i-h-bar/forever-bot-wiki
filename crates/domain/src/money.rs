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

impl std::fmt::Display for Money {
    /// `30g 46s 31c`, zero parts left out; no money is `0c`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let c = self.0;
        let parts = [(c / 10_000, "g"), (c / 100 % 100, "s"), (c % 100, "c")];
        let mut wrote = false;
        for (n, unit) in parts.into_iter().filter(|(n, _)| *n > 0) {
            if wrote {
                f.write_str(" ")?;
            }
            write!(f, "{n}{unit}")?;
            wrote = true;
        }
        if !wrote {
            f.write_str("0c")?;
        }
        Ok(())
    }
}
