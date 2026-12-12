//! The whole catalog an ingest run produces.

use std::collections::BTreeMap;

use crate::{
    GameObject, Item, ItemSource, NamedArea, NamedFaction, NamedMap, NamedZone, Npc, Quest,
    QuestEnd, QuestObjective, QuestPrereq, QuestReward, QuestStart, QuestStep, Spawn,
};

/// Everything the catalog holds, ready to write.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CatalogData {
    /// Items.
    pub items: Vec<Item>,
    /// NPCs.
    pub npcs: Vec<Npc>,
    /// Game objects.
    pub objects: Vec<GameObject>,
    /// Quests.
    pub quests: Vec<Quest>,
    /// Quest givers.
    pub quest_starts: Vec<QuestStart>,
    /// Quest turn-ins.
    pub quest_ends: Vec<QuestEnd>,
    /// Quest objectives.
    pub quest_objectives: Vec<QuestObjective>,
    /// Quest prerequisites.
    pub quest_prereqs: Vec<QuestPrereq>,
    /// Quest rewards.
    pub quest_rewards: Vec<QuestReward>,
    /// Quest guide steps.
    pub quest_steps: Vec<QuestStep>,
    /// Item sources.
    pub item_sources: Vec<ItemSource>,
    /// Spawns.
    pub spawns: Vec<Spawn>,
    /// Zones.
    pub zones: Vec<NamedZone>,
    /// Areas.
    pub areas: Vec<NamedArea>,
    /// Factions.
    pub factions: Vec<NamedFaction>,
    /// Maps.
    pub maps: Vec<NamedMap>,
}

/// Row counts per catalog table name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowCounts(pub BTreeMap<String, u64>);

impl RowCounts {
    /// The count for a table, 0 when absent.
    #[must_use]
    pub fn get(&self, table: &str) -> u64 {
        self.0.get(table).copied().unwrap_or(0)
    }
}

fn len(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

impl CatalogData {
    /// Row counts for every catalog table, child tables included.
    #[must_use]
    pub fn counts(&self) -> RowCounts {
        let stats = self
            .items
            .iter()
            .filter_map(|i| i.stats.as_ref())
            .map(|s| s.values.len())
            .sum();
        let effects = self.items.iter().map(|i| i.effects.len()).sum();
        let pairs = [
            ("item", self.items.len()),
            ("item_stat", stats),
            ("item_effect_line", effects),
            ("item_source", self.item_sources.len()),
            ("npc", self.npcs.len()),
            ("object", self.objects.len()),
            ("spawn", self.spawns.len()),
            ("quest", self.quests.len()),
            ("quest_start", self.quest_starts.len()),
            ("quest_end", self.quest_ends.len()),
            ("quest_objective", self.quest_objectives.len()),
            ("quest_prereq", self.quest_prereqs.len()),
            ("quest_reward", self.quest_rewards.len()),
            ("quest_step", self.quest_steps.len()),
            ("zone", self.zones.len()),
            ("area", self.areas.len()),
            ("faction", self.factions.len()),
            ("map", self.maps.len()),
        ];
        RowCounts(
            pairs
                .into_iter()
                .map(|(k, v)| (k.to_owned(), len(v)))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Hundredths, Item, ItemId, ItemStats, StatKey, StatsSource};

    fn item_with_stats(id: u32, n: usize) -> Item {
        Item {
            stats: Some(ItemStats {
                values: vec![(StatKey::Str, Hundredths(100)); n],
                ..ItemStats::default()
            }),
            stats_source: StatsSource::Forever,
            ..Item::bare(ItemId::new(id))
        }
    }

    #[test]
    fn counts_sum_child_rows() {
        let c = CatalogData {
            items: vec![item_with_stats(1, 3), item_with_stats(2, 1)],
            ..CatalogData::default()
        };
        let n = c.counts();
        assert_eq!((n.get("item"), n.get("item_stat"), n.get("npc")), (2, 4, 0));
        assert_eq!(n.0.len(), 18);
    }
}
