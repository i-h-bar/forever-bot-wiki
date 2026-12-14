//! Non-player characters.

use crate::NpcId;
use crate::item::u8_enum;

u8_enum!(
    /// NPC classification.
    NpcRank { Normal = 0, Elite = 1, RareElite = 2, Boss = 3, Rare = 4 }
);

/// A non-player character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Npc {
    /// ID.
    pub id: NpcId,
    /// Name.
    pub name: Option<String>,
    /// Subtitle, e.g. `<Weapon Merchant>`.
    pub subname: Option<String>,
    /// Lowest level.
    pub level_min: Option<u16>,
    /// Highest level.
    pub level_max: Option<u16>,
    /// Classification.
    pub rank: Option<NpcRank>,
    /// Faction template.
    pub faction_template: Option<u32>,
}
