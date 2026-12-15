//! View models: what the bot shows, independent of Discord.

use crate::{
    ChanceTenths, EntityKind, EntityRef, GameObject, Item, Npc, ObjectiveKind, Quality, Quest,
    QuestStep,
};

/// A list of related entities shown under a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RelationKind {
    /// NPCs that drop an item.
    DroppedBy,
    /// Objects and container items holding an item.
    ContainedIn,
    /// Quests rewarding an item.
    RewardedBy,
    /// The quest an item starts.
    StartsQuest,
    /// Items a quest rewards.
    Rewards,
    /// Who starts and ends a quest.
    Parties,
    /// A quest's prerequisites.
    Requires,
    /// Items an NPC drops.
    Drops,
    /// Quests an NPC or object starts or ends.
    Quests,
    /// Items an object contains.
    Contains,
}

impl RelationKind {
    /// Every relation kind.
    pub const ALL: [Self; 10] = [
        Self::DroppedBy,
        Self::ContainedIn,
        Self::RewardedBy,
        Self::StartsQuest,
        Self::Rewards,
        Self::Parties,
        Self::Requires,
        Self::Drops,
        Self::Quests,
        Self::Contains,
    ];

    /// The stable name used in component IDs.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::DroppedBy => "dropped-by",
            Self::ContainedIn => "contained-in",
            Self::RewardedBy => "rewarded-by",
            Self::StartsQuest => "starts",
            Self::Rewards => "rewards",
            Self::Parties => "parties",
            Self::Requires => "requires",
            Self::Drops => "drops",
            Self::Quests => "quests",
            Self::Contains => "contains",
        }
    }

    /// The inverse of [`Self::slug`].
    #[must_use]
    pub fn from_slug(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.slug() == s)
    }

    /// The heading shown to people.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::DroppedBy => "Dropped by",
            Self::ContainedIn => "Contained in",
            Self::RewardedBy => "Rewarded by",
            Self::StartsQuest => "Starts",
            Self::Rewards => "Rewards",
            Self::Parties => "Giver / turn-in",
            Self::Requires => "Requires",
            Self::Drops => "Drops",
            Self::Quests => "Quests",
            Self::Contains => "Contains",
        }
    }

    /// Whether this relation belongs under an entity of kind `parent`.
    #[must_use]
    pub const fn allows(self, parent: EntityKind) -> bool {
        matches!(
            (self, parent),
            (
                Self::DroppedBy | Self::ContainedIn | Self::RewardedBy | Self::StartsQuest,
                EntityKind::Item
            ) | (
                Self::Rewards | Self::Parties | Self::Requires,
                EntityKind::Quest
            ) | (Self::Drops, EntityKind::Npc)
                | (Self::Contains, EntityKind::Object)
                | (Self::Quests, EntityKind::Npc | EntityKind::Object)
        )
    }
}

/// The relations a view of `kind` shows, in order.
#[must_use]
pub const fn relations_for(kind: EntityKind) -> &'static [RelationKind] {
    match kind {
        EntityKind::Item => &[
            RelationKind::DroppedBy,
            RelationKind::ContainedIn,
            RelationKind::RewardedBy,
            RelationKind::StartsQuest,
        ],
        EntityKind::Quest => &[
            RelationKind::Rewards,
            RelationKind::Parties,
            RelationKind::Requires,
        ],
        EntityKind::Npc => &[RelationKind::Drops, RelationKind::Quests],
        EntityKind::Object => &[RelationKind::Contains, RelationKind::Quests],
    }
}

/// A relation of one entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Relation {
    /// Whose relation.
    pub parent: EntityRef,
    /// Which relation.
    pub kind: RelationKind,
}

impl Relation {
    /// `None` when `kind` does not belong under `parent`'s kind.
    #[must_use]
    pub const fn new(parent: EntityRef, kind: RelationKind) -> Option<Self> {
        if kind.allows(parent.kind()) {
            Some(Self { parent, kind })
        } else {
            None
        }
    }
}

/// Entries per relation page (Discord's select limit).
pub const PAGE_SIZE: u16 = 25;

/// How an entry relates to its parent, where that matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryRole {
    /// Starts the quest.
    Starts,
    /// Ends the quest.
    Ends,
    /// Starts and ends the quest.
    StartsAndEnds,
    /// A choice reward.
    Choice,
    /// A breadcrumb prerequisite.
    Breadcrumb,
}

/// One related entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationEntry {
    /// The entity.
    pub entity: EntityRef,
    /// Its name.
    pub name: Option<String>,
    /// Item quality, for items.
    pub quality: Option<Quality>,
    /// Lowest level (NPC level or quest level).
    pub level_min: Option<u16>,
    /// Highest level.
    pub level_max: Option<u16>,
    /// Where it mostly spawns.
    pub zone: Option<String>,
    /// Drop chance.
    pub chance: Option<ChanceTenths>,
    /// Reward count.
    pub count: Option<i32>,
    /// Role, where relevant.
    pub role: Option<EntryRole>,
}

/// One of several entities a name search found, with enough to tell them apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The entity.
    pub entity: EntityRef,
    /// Its name.
    pub name: String,
    /// Item quality, for items.
    pub quality: Option<Quality>,
    /// Item level, for items.
    pub item_level: Option<u16>,
    /// Lowest level (NPC level or quest level).
    pub level_min: Option<u16>,
    /// Highest level.
    pub level_max: Option<u16>,
    /// Where it mostly spawns.
    pub zone: Option<String>,
}

/// One page of a relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationPage {
    /// Which relation.
    pub relation: Relation,
    /// The parent's name, for list headings.
    pub parent_name: Option<String>,
    /// Zero-based page number.
    pub page: u16,
    /// Entries across all pages.
    pub total: u32,
    /// This page's entries, at most [`PAGE_SIZE`].
    pub entries: Vec<RelationEntry>,
}

impl RelationPage {
    /// Number of pages, at least 1.
    #[must_use]
    pub fn pages(&self) -> u16 {
        let pages = self.total.div_ceil(u32::from(PAGE_SIZE)).max(1);
        u16::try_from(pages).unwrap_or(u16::MAX)
    }
}

/// The data a view was built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataVersion {
    /// forever-db release, e.g. `2026.12.1`.
    pub forever_db: String,
    /// Forever client build, e.g. `1.60.1.71346`.
    pub client_build: String,
}

/// One spawn location.
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnLine {
    /// Zone or instance name.
    pub zone: Option<String>,
    /// Percent from the left of the zone map.
    pub x_pct: Option<f64>,
    /// Percent from the top.
    pub y_pct: Option<f64>,
}

/// Where an NPC or object spawns.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Spawns {
    /// All spawn points.
    pub total: u32,
    /// Up to three of them.
    pub shown: Vec<SpawnLine>,
}

/// An item and its relations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemView {
    /// The item.
    pub item: Item,
    /// Gone from the current game data.
    pub removed: bool,
    /// Non-empty relations, page 0, in [`relations_for`] order.
    pub relations: Vec<RelationPage>,
}

/// One quest objective with its target's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectiveLine {
    /// What it asks for.
    pub kind: ObjectiveKind,
    /// The target entity, when it is one.
    pub target: Option<EntityRef>,
    /// The target's name.
    pub name: Option<String>,
    /// How many.
    pub count: Option<u32>,
}

/// A reputation reward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepLine {
    /// Faction name.
    pub faction: Option<String>,
    /// Amount, negative for losses.
    pub amount: Option<i32>,
}

/// A quest and its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestView {
    /// The quest.
    pub quest: Quest,
    /// Zone or sort name.
    pub zone: Option<String>,
    /// Objectives in order.
    pub objectives: Vec<ObjectiveLine>,
    /// Reputation rewards.
    pub reputation: Vec<RepLine>,
    /// Polestar guide steps in order.
    pub steps: Vec<QuestStep>,
    /// Gone from the current game data.
    pub removed: bool,
    /// Non-empty relations, page 0.
    pub relations: Vec<RelationPage>,
}

/// An NPC and its relations.
#[derive(Debug, Clone, PartialEq)]
pub struct NpcView {
    /// The NPC.
    pub npc: Npc,
    /// Where it spawns.
    pub spawns: Spawns,
    /// Gone from the current game data.
    pub removed: bool,
    /// Non-empty relations, page 0.
    pub relations: Vec<RelationPage>,
}

/// A game object and its relations.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectView {
    /// The object.
    pub object: GameObject,
    /// Where it spawns.
    pub spawns: Spawns,
    /// Gone from the current game data.
    pub removed: bool,
    /// Non-empty relations, page 0.
    pub relations: Vec<RelationPage>,
}

/// Any entity's view.
#[derive(Debug, Clone, PartialEq)]
pub enum EntityView {
    /// An item.
    Item(ItemView),
    /// A quest.
    Quest(QuestView),
    /// An NPC.
    Npc(NpcView),
    /// A game object.
    Object(ObjectView),
}

impl EntityView {
    /// Which entity this shows.
    #[must_use]
    pub const fn entity(&self) -> EntityRef {
        match self {
            Self::Item(v) => EntityRef::Item(v.item.id),
            Self::Quest(v) => EntityRef::Quest(v.quest.id),
            Self::Npc(v) => EntityRef::Npc(v.npc.id),
            Self::Object(v) => EntityRef::Object(v.object.id),
        }
    }

    /// The entity's name or title.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Item(v) => v.item.name.as_deref(),
            Self::Quest(v) => v.quest.title.as_deref(),
            Self::Npc(v) => v.npc.name.as_deref(),
            Self::Object(v) => v.object.name.as_deref(),
        }
    }

    /// Its relations.
    #[must_use]
    pub fn relations(&self) -> &[RelationPage] {
        match self {
            Self::Item(v) => &v.relations,
            Self::Quest(v) => &v.relations,
            Self::Npc(v) => &v.relations,
            Self::Object(v) => &v.relations,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{entry_detail, entry_label};
    use crate::{ChanceTenths, EntityKind, EntityRef, ItemId, NpcId, ObjectId};

    #[test]
    fn relation_slugs_round_trip() {
        for k in RelationKind::ALL {
            assert_eq!(RelationKind::from_slug(k.slug()), Some(k));
        }
        assert_eq!(RelationKind::from_slug("nope"), None);
        assert_eq!(RelationKind::Parties.title(), "Giver / turn-in");
    }

    #[test]
    fn relations_only_attach_to_their_parents() {
        let item = EntityRef::Item(ItemId::new(1));
        let npc = EntityRef::Npc(NpcId::new(1));
        let obj = EntityRef::Object(ObjectId::new(1));
        assert!(Relation::new(item, RelationKind::DroppedBy).is_some());
        assert!(Relation::new(npc, RelationKind::DroppedBy).is_none());
        assert!(Relation::new(npc, RelationKind::Quests).is_some());
        assert!(Relation::new(obj, RelationKind::Quests).is_some());
        for kind in EntityKind::ALL {
            assert!(relations_for(kind).iter().all(|r| r.allows(kind)));
        }
        let every: usize = EntityKind::ALL
            .iter()
            .map(|k| relations_for(*k).len())
            .sum();
        assert_eq!(every, 11); // Quests appears for NPCs and objects
    }

    #[test]
    fn page_count_rounds_up_and_is_never_zero() {
        let mut p = RelationPage {
            relation: Relation::new(EntityRef::Item(ItemId::new(1)), RelationKind::DroppedBy)
                .unwrap(),
            parent_name: None,
            page: 0,
            total: 0,
            entries: vec![],
        };
        assert_eq!(p.pages(), 1);
        p.total = 25;
        assert_eq!(p.pages(), 1);
        p.total = 26;
        assert_eq!(p.pages(), 2);
        p.total = 50;
        assert_eq!(p.pages(), 2);
    }

    #[test]
    fn entry_details_join_known_parts() {
        let mut e = RelationEntry {
            entity: EntityRef::Npc(NpcId::new(5)),
            name: None,
            quality: None,
            level_min: Some(10),
            level_max: Some(12),
            zone: Some("Durotar".into()),
            chance: Some(ChanceTenths(66)),
            count: None,
            role: None,
        };
        assert_eq!(entry_detail(&e), "Level 10–12 · Durotar · 6.6%");
        assert_eq!(entry_label(&e), "Npc #5");
        e.chance = Some(ChanceTenths(0));
        e.count = Some(2);
        e.role = Some(EntryRole::Choice);
        e.zone = None;
        assert_eq!(entry_detail(&e), "Level 10–12 · ×2 · Choice · <0.1%");
        e.name = Some("Edwin *VanCleef*".into());
        assert_eq!(entry_label(&e), "Edwin *VanCleef*");
    }
}
