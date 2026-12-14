//! Identifiers.

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u32);

        impl $name {
            /// Wraps a raw identifier.
            #[must_use]
            pub const fn new(id: u32) -> Self {
                Self(id)
            }

            /// The raw identifier.
            #[must_use]
            pub const fn get(self) -> u32 {
                self.0
            }
        }
    )*};
}

ids!(
    /// An item.
    ItemId,
    /// A quest.
    QuestId,
    /// A non-player character.
    NpcId,
    /// A game object (chest, herb, sign...).
    ObjectId,
    /// A world map (continent or instance).
    MapId,
    /// An in-game UI map (the zone map a player opens).
    UiMapId,
    /// An area (zone or sub-zone).
    AreaId,
    /// A faction.
    FactionId,
    /// A spell.
    SpellId,
    /// A client file data ID for an icon.
    IconFileId,
);
