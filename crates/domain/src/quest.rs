//! Quests and their parts.

use crate::{AreaId, ItemId, Money, NpcId, ObjectId, QuestId};

/// Generates a fieldless enum with `as_str` returning forever-db spellings.
macro_rules! str_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident => $s:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name { $($(#[$vm])* $v),* }

        impl $name {
            /// The forever-db spelling.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$v => $s),* }
            }
        }
    };
}

/// Which faction may take a quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Side {
    /// Both factions.
    Both = 0,
    /// Alliance only.
    Alliance = 1,
    /// Horde only.
    Horde = 2,
}

/// A quest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quest {
    /// ID.
    pub id: QuestId,
    /// Title.
    pub title: Option<String>,
    /// Quest level.
    pub level: Option<u16>,
    /// Minimum character level.
    pub min_level: Option<u16>,
    /// Race mask (0 = any).
    pub races: u32,
    /// Class mask (0 = any).
    pub classes: u32,
    /// Faction.
    pub side: Side,
    /// Experience reward.
    pub xp: Option<u32>,
    /// Money reward.
    pub money: Option<Money>,
    /// Quest type.
    pub quest_type: Option<u32>,
    /// Zone or sort area.
    pub zone_area: Option<AreaId>,
    /// Repeatable.
    pub repeatable: bool,
}

/// Who or what starts or ends a quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum QuestParty {
    /// An NPC.
    Npc(NpcId),
    /// A game object.
    Object(ObjectId),
    /// An item (starts only).
    Item(ItemId),
}

impl QuestParty {
    /// `"npc"`, `"object"` or `"item"`.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Npc(_) => "npc",
            Self::Object(_) => "object",
            Self::Item(_) => "item",
        }
    }

    /// The raw ID of the party.
    #[must_use]
    pub const fn entity_id(self) -> u32 {
        match self {
            Self::Npc(id) => id.get(),
            Self::Object(id) => id.get(),
            Self::Item(id) => id.get(),
        }
    }
}

/// A quest giver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestStart {
    /// Quest.
    pub quest: QuestId,
    /// Giver.
    pub by: QuestParty,
}

/// A quest turn-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestEnd {
    /// Quest.
    pub quest: QuestId,
    /// Receiver.
    pub by: QuestParty,
}

str_enum!(
    /// What an objective asks for.
    ObjectiveKind { Kill => "kill", Item => "item", Object => "object", Event => "event", Talk => "talk" }
);

/// One quest objective.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestObjective {
    /// Quest.
    pub quest: QuestId,
    /// Position.
    pub n: u16,
    /// Kind.
    pub kind: ObjectiveKind,
    /// Target entity, by kind.
    pub target: Option<u32>,
    /// How many.
    pub count: Option<u32>,
}

str_enum!(
    /// How a quest's prerequisites combine.
    PrereqMode { All => "all", Any => "any" }
);

/// A prerequisite quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestPrereq {
    /// Quest.
    pub quest: QuestId,
    /// Prerequisite.
    pub pre: QuestId,
    /// Combination mode.
    pub mode: PrereqMode,
    /// The prerequisite is a breadcrumb.
    pub breadcrumb: bool,
}

str_enum!(
    /// What a reward row grants.
    RewardKind { Item => "item", Choice => "choice", Rep => "rep" }
);

/// A quest reward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestReward {
    /// Quest.
    pub quest: QuestId,
    /// Kind.
    pub kind: RewardKind,
    /// Item or faction ID.
    pub id: u32,
    /// Item count, or reputation (negative for losses).
    pub count: i32,
}

/// A Polestar guide step for a quest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestStep {
    /// Step ID.
    pub id: String,
    /// Quest.
    pub quest: QuestId,
    /// Position.
    pub n: u16,
    /// Action, e.g. `"accept"`.
    pub action: String,
    /// Step text.
    pub text: Option<String>,
}
