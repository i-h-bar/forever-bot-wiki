//! Where items come from.

use crate::{ItemId, NpcId, ObjectId};

/// Who or what an item comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceRef {
    /// Dropped by an NPC.
    Npc(NpcId),
    /// Looted from a game object.
    Object(ObjectId),
    /// Contained in another item.
    Item(ItemId),
}

impl SourceRef {
    /// `"npc"`, `"object"` or `"item"`.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Npc(_) => "npc",
            Self::Object(_) => "object",
            Self::Item(_) => "item",
        }
    }

    /// The raw ID of the source.
    #[must_use]
    pub const fn entity_id(self) -> u32 {
        match self {
            Self::Npc(id) => id.get(),
            Self::Object(id) => id.get(),
            Self::Item(id) => id.get(),
        }
    }
}

/// A drop chance in tenths of a percent (`6.6%` is `66`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChanceTenths(pub u16);

impl ChanceTenths {
    /// Rounds `v * 10`; `None` if negative, not finite, or above 100%.
    #[must_use]
    pub fn from_percent(v: f64) -> Option<Self> {
        let t = (v * 10.0).round();
        if !t.is_finite() || !(0.0..=1000.0).contains(&t) || v < 0.0 {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "range-checked to 0..=1000 above"
        )]
        Some(Self(t as u16))
    }
}

/// One way to obtain an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemSource {
    /// The item.
    pub item: ItemId,
    /// Where it comes from.
    pub from: SourceRef,
    /// Drop chance, when known.
    pub chance: Option<ChanceTenths>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chance_tenths_bounds() {
        assert_eq!(ChanceTenths::from_percent(6.6).unwrap().0, 66);
        assert_eq!(ChanceTenths::from_percent(100.0).unwrap().0, 1000);
        assert!(ChanceTenths::from_percent(-0.1).is_none());
        assert!(ChanceTenths::from_percent(100.1).is_none());
        assert!(ChanceTenths::from_percent(f64::INFINITY).is_none());
    }
}
