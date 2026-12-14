//! What each source adapter hands to the ingest, before assembly.

use wowbot_domain::{
    Bonding, ClientBuild, ForeverDbVersion, GameObject, IconFileId, ItemDbCommit, ItemId,
    ItemSource, ItemStats, MapFrame, Money, NamedArea, NamedFaction, NamedMap, Npc, Quality, Quest,
    QuestEnd, QuestId, QuestObjective, QuestPrereq, QuestReward, QuestStart, QuestStep, Spawn,
    SpellId, UiMapId,
};

/// An item as forever-db lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FdbItem {
    /// ID.
    pub id: ItemId,
    /// Name.
    pub name: Option<String>,
    /// Quest item flag.
    pub quest_item: bool,
}

/// One forever-db release, converted.
#[derive(Debug, Clone, PartialEq)]
pub struct ForeverDbData {
    /// Release version.
    pub version: ForeverDbVersion,
    /// Client build the release was extracted from.
    pub client_build: ClientBuild,
    /// Items.
    pub items: Vec<FdbItem>,
    /// NPCs.
    pub npcs: Vec<Npc>,
    /// Objects.
    pub objects: Vec<GameObject>,
    /// Quests.
    pub quests: Vec<Quest>,
    /// Quest givers.
    pub quest_starts: Vec<QuestStart>,
    /// Quest turn-ins.
    pub quest_ends: Vec<QuestEnd>,
    /// Objectives.
    pub quest_objectives: Vec<QuestObjective>,
    /// Prerequisites.
    pub quest_prereqs: Vec<QuestPrereq>,
    /// Rewards.
    pub quest_rewards: Vec<QuestReward>,
    /// Guide steps.
    pub quest_steps: Vec<QuestStep>,
    /// Item sources.
    pub item_sources: Vec<ItemSource>,
    /// Spawns, without locations.
    pub spawns: Vec<Spawn>,
    /// UI map frames.
    pub map_frames: Vec<MapFrame>,
}

/// One record of Polestar's item database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolestarItem {
    /// ID.
    pub id: ItemId,
    /// Inventory type.
    pub inventory_type: u8,
    /// Item level.
    pub item_level: u16,
    /// Required level.
    pub required_level: u8,
    /// Quality.
    pub quality: Quality,
    /// Class.
    pub class_id: u8,
    /// Subclass.
    pub subclass_id: u8,
    /// Stats.
    pub stats: ItemStats,
}

/// Polestar's item database at one commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemDbData {
    /// Commit read.
    pub commit: ItemDbCommit,
    /// Era records (`Items.lua`).
    pub base: Vec<PolestarItem>,
    /// Forever records (`Forever.lua`), replacing Era records whole.
    pub forever: Vec<PolestarItem>,
}

/// An `ItemSparse` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientItemRow {
    /// ID.
    pub id: ItemId,
    /// Inventory type.
    pub inventory_type: u8,
    /// Item level.
    pub item_level: u16,
    /// Required level.
    pub required_level: u8,
    /// Quality.
    pub quality: Option<Quality>,
    /// Binding.
    pub bonding: Option<Bonding>,
    /// Sell price.
    pub sell_price: Money,
    /// Flavour text.
    pub flavour: Option<String>,
    /// Quest started.
    pub starts_quest: Option<QuestId>,
}

/// An `Item` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientItemClass {
    /// ID.
    pub id: ItemId,
    /// Class.
    pub class_id: u8,
    /// Subclass.
    pub subclass_id: u8,
    /// Icon file.
    pub icon_file: Option<IconFileId>,
}

/// An item's spell effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientItemEffect {
    /// Item.
    pub item: ItemId,
    /// Client trigger type.
    pub trigger_type: u8,
    /// Spell.
    pub spell: SpellId,
}

/// One effect of a spell: the values its description template refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSpellEffect {
    /// Effect index, from 0 (the template's `$s1` is index 0).
    pub index: u8,
    /// Smallest amount, in hundredths of a point.
    pub min_hundredths: i32,
    /// Largest amount, in hundredths; equal to the minimum unless the amount varies.
    pub max_hundredths: i32,
    /// Aura tick period in milliseconds; 0 when the effect does not tick.
    pub period_ms: u32,
    /// How many targets the effect chains to (`$x`).
    pub chain_targets: u32,
}

/// A spell's description template and the values it can refer to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSpell {
    /// Spell.
    pub id: SpellId,
    /// `Description_lang`, a template such as `Increases Strength by $s1 for $d.`
    pub description: String,
    /// Duration in milliseconds; `None` when unknown or unlimited.
    pub duration_ms: Option<u32>,
    /// Effects (difficulty 0 only).
    pub effects: Vec<ClientSpellEffect>,
}

/// The Forever client tables at one build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeverClientTables {
    /// Build read.
    pub build: ClientBuild,
    /// `ItemSparse`.
    pub items: Vec<ClientItemRow>,
    /// `Item`.
    pub item_classes: Vec<ClientItemClass>,
    /// Item effects.
    pub effects: Vec<ClientItemEffect>,
    /// Spell names.
    pub spell_names: Vec<(SpellId, String)>,
    /// Spell description templates and their values.
    pub spells: Vec<ClientSpell>,
    /// Icon file names (`Interface\ICONS\` entries only).
    pub icon_files: Vec<(IconFileId, String)>,
    /// UI map names.
    pub zones: Vec<(UiMapId, String)>,
    /// Map names.
    pub maps: Vec<NamedMap>,
    /// Area names.
    pub areas: Vec<NamedArea>,
    /// Faction names.
    pub factions: Vec<NamedFaction>,
}

/// The Classic Era client tables at one build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EraClientTables {
    /// Build read.
    pub build: ClientBuild,
    /// `ItemSparse`.
    pub items: Vec<ClientItemRow>,
    /// Item effects.
    pub effects: Vec<ClientItemEffect>,
    /// Spell names.
    pub spell_names: Vec<(SpellId, String)>,
    /// Spell description templates and their values.
    pub spells: Vec<ClientSpell>,
}

/// Fallback drop sources from a Classic Era loot database, for drops forever-db lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LootData {
    /// Where the data came from, e.g. `pfQuest@104f356`.
    pub origin: String,
    /// NPC and object drops, chance when known.
    pub sources: Vec<ItemSource>,
}
