//! Assembling the catalog from every source.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

use wowbot_domain::{
    CatalogData, EffectTrigger, IconFileId, IconName, Item, ItemEffectLine, ItemId, ItemSource,
    NamedZone, NpcId, ObjectId, SourceRef, SpellId, StatsSource, UiMapId, locate,
};

use crate::records::{
    ClientItemClass, ClientItemEffect, ClientItemRow, ClientSpell, EraClientTables,
    ForeverClientTables, ForeverDbData, ItemDbData, LootData, PolestarItem,
};
use crate::spell_text::Spellbook;

/// The assembled catalog and how many duplicate upstream rows were dropped.
#[derive(Debug, Clone, PartialEq)]
pub struct Assembled {
    /// The catalog to write.
    pub catalog: CatalogData,
    /// Rows dropped per table because an earlier row had the same key.
    pub dropped_duplicates: BTreeMap<&'static str, u64>,
}

/// Keeps the first row per key, counting drops under `table`.
fn dedupe<T, K: Hash + Eq>(
    rows: Vec<T>,
    table: &'static str,
    drops: &mut BTreeMap<&'static str, u64>,
    key: impl Fn(&T) -> K,
) -> Vec<T> {
    let mut seen = HashSet::with_capacity(rows.len());
    let before = rows.len();
    let kept: Vec<T> = rows.into_iter().filter(|r| seen.insert(key(r))).collect();
    let dropped = before - kept.len();
    if dropped > 0 {
        *drops.entry(table).or_default() += u64::try_from(dropped).unwrap_or(u64::MAX);
    }
    kept
}

/// First row per key wins.
fn index<T, K: Hash + Eq>(rows: Vec<T>, key: impl Fn(&T) -> K) -> HashMap<K, T> {
    let mut map = HashMap::with_capacity(rows.len());
    for r in rows {
        if let Entry::Vacant(e) = map.entry(key(&r)) {
            e.insert(r);
        }
    }
    map
}

fn group_effects(effects: Vec<ClientItemEffect>) -> HashMap<ItemId, Vec<ClientItemEffect>> {
    let mut map: HashMap<ItemId, Vec<ClientItemEffect>> = HashMap::new();
    for e in effects {
        map.entry(e.item).or_default().push(e);
    }
    map
}

fn effect_lines(
    effects: Option<&Vec<ClientItemEffect>>,
    names: &HashMap<SpellId, String>,
    spells: &HashMap<SpellId, ClientSpell>,
) -> Vec<ItemEffectLine> {
    let book = Spellbook::new(spells, names);
    let mut found: Vec<(EffectTrigger, SpellId, &String)> = effects
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let trigger = EffectTrigger::from_client(e.trigger_type)?;
            Some((trigger, e.spell, names.get(&e.spell)?))
        })
        .collect();
    found.sort_by_key(|(t, s, _)| (*t, *s));
    found
        .into_iter()
        .zip(1..=u8::MAX)
        .map(|((trigger, spell, name), n)| ItemEffectLine {
            n,
            trigger,
            spell,
            spell_name: name.clone(),
            description: book.describe(spell),
        })
        .collect()
}

struct ItemSources {
    forever_stats: HashMap<ItemId, PolestarItem>,
    base_stats: HashMap<ItemId, PolestarItem>,
    forever_rows: HashMap<ItemId, ClientItemRow>,
    era_rows: HashMap<ItemId, ClientItemRow>,
    classes: HashMap<ItemId, ClientItemClass>,
    icons: HashMap<IconFileId, String>,
    forever_effects: HashMap<ItemId, Vec<ClientItemEffect>>,
    era_effects: HashMap<ItemId, Vec<ClientItemEffect>>,
    forever_spells: HashMap<SpellId, String>,
    era_spells: HashMap<SpellId, String>,
    forever_spell_text: HashMap<SpellId, ClientSpell>,
    era_spell_text: HashMap<SpellId, ClientSpell>,
}

impl ItemSources {
    fn item(&self, id: ItemId, name: Option<String>, quest_item: bool) -> Item {
        let mut item = Item {
            name,
            quest_item,
            ..Item::bare(id)
        };
        let polestar = self
            .forever_stats
            .get(&id)
            .map(|p| (p, StatsSource::Forever))
            .or_else(|| self.base_stats.get(&id).map(|p| (p, StatsSource::Era)));
        let forever_row = self.forever_rows.get(&id);
        let client_row = forever_row.or_else(|| self.era_rows.get(&id));
        let class = self.classes.get(&id);

        if let Some((p, source)) = polestar {
            item.inventory_type = p.inventory_type;
            item.item_level = Some(p.item_level);
            item.required_level = Some(p.required_level);
            item.quality = Some(p.quality);
            item.class_id = Some(p.class_id);
            item.subclass_id = Some(p.subclass_id);
            item.stats = Some(p.stats.clone());
            item.stats_source = source;
        } else if let Some(r) = client_row {
            item.inventory_type = r.inventory_type;
            item.item_level = Some(r.item_level);
            item.required_level = Some(r.required_level);
            item.quality = r.quality;
            item.class_id = class.map(|c| c.class_id);
            item.subclass_id = class.map(|c| c.subclass_id);
        }
        if let Some(r) = client_row {
            item.bonding = r.bonding;
            item.sell_price = Some(r.sell_price);
            item.flavour.clone_from(&r.flavour);
            item.starts_quest = r.starts_quest;
        }
        item.effects = if forever_row.is_some() {
            effect_lines(
                self.forever_effects.get(&id),
                &self.forever_spells,
                &self.forever_spell_text,
            )
        } else {
            effect_lines(
                self.era_effects.get(&id),
                &self.era_spells,
                &self.era_spell_text,
            )
        };
        item.icon = class
            .and_then(|c| c.icon_file)
            .and_then(|f| self.icons.get(&f))
            .and_then(|f| IconName::from_file_name(f));
        item
    }
}

/// Adds fallback drops for (item, NPC or object) pairs forever-db lacks, when
/// the catalog knows both ends; forever-db's own rows always win.
fn add_fallback_loot(catalog: &mut CatalogData, loot: Vec<ItemSource>) {
    let items: HashSet<ItemId> = catalog.items.iter().map(|i| i.id).collect();
    let npcs: HashSet<NpcId> = catalog.npcs.iter().map(|n| n.id).collect();
    let objects: HashSet<ObjectId> = catalog.objects.iter().map(|o| o.id).collect();
    let mut seen: HashSet<(ItemId, SourceRef)> = catalog
        .item_sources
        .iter()
        .map(|s| (s.item, s.from))
        .collect();
    let known = |s: &ItemSource| {
        items.contains(&s.item)
            && match s.from {
                SourceRef::Npc(id) => npcs.contains(&id),
                SourceRef::Object(id) => objects.contains(&id),
                SourceRef::Item(_) => false,
            }
    };
    let added: Vec<ItemSource> = loot
        .into_iter()
        .filter(|s| known(s) && seen.insert((s.item, s.from)))
        .collect();
    catalog.item_sources.extend(added);
}

/// Combines every source into one catalog (spec 7.2, 7.3, 7.5): Polestar
/// stats, client fields from Forever then Era, effects, icons and spawn
/// locations, keeping the first row for every duplicated key.
#[must_use]
pub fn assemble(
    fdb: ForeverDbData,
    items: ItemDbData,
    forever: ForeverClientTables,
    era: EraClientTables,
    loot: LootData,
) -> Assembled {
    let mut drops = BTreeMap::new();
    let d = &mut drops;
    let sources = ItemSources {
        forever_stats: index(items.forever, |p| p.id),
        base_stats: index(items.base, |p| p.id),
        forever_rows: index(forever.items, |r| r.id),
        era_rows: index(era.items, |r| r.id),
        classes: index(forever.item_classes, |c| c.id),
        icons: forever.icon_files.into_iter().rev().collect(),
        forever_effects: group_effects(forever.effects),
        era_effects: group_effects(era.effects),
        forever_spells: forever.spell_names.into_iter().rev().collect(),
        era_spells: era.spell_names.into_iter().rev().collect(),
        forever_spell_text: index(forever.spells, |s| s.id),
        era_spell_text: index(era.spells, |s| s.id),
    };

    let items = dedupe(fdb.items, "item", d, |i| i.id)
        .into_iter()
        .map(|i| sources.item(i.id, i.name, i.quest_item))
        .collect();

    let frames = fdb.map_frames;
    let spawns = dedupe(fdb.spawns, "spawn", d, |s| {
        (s.kind, s.entity_id, s.map, s.n)
    })
    .into_iter()
    .map(|mut s| {
        s.location = locate(s.map, s.x, s.y, &frames);
        s
    })
    .collect();

    let zone_names: HashMap<UiMapId, String> = forever.zones.into_iter().rev().collect();
    let zones = frames
        .iter()
        .filter_map(|f| {
            zone_names.get(&f.ui_map).map(|name| NamedZone {
                ui_map: f.ui_map,
                map: f.map,
                name: name.clone(),
            })
        })
        .collect();

    let mut catalog = CatalogData {
        items,
        npcs: dedupe(fdb.npcs, "npc", d, |n| n.id),
        objects: dedupe(fdb.objects, "object", d, |o| o.id),
        quests: dedupe(fdb.quests, "quest", d, |q| q.id),
        quest_starts: dedupe(fdb.quest_starts, "quest_start", d, |s| (s.quest, s.by)),
        quest_ends: dedupe(fdb.quest_ends, "quest_end", d, |e| (e.quest, e.by)),
        quest_objectives: dedupe(fdb.quest_objectives, "quest_objective", d, |o| {
            (o.quest, o.n)
        }),
        quest_prereqs: dedupe(fdb.quest_prereqs, "quest_prereq", d, |p| (p.quest, p.pre)),
        quest_rewards: dedupe(fdb.quest_rewards, "quest_reward", d, |r| {
            (r.quest, r.kind, r.id)
        }),
        quest_steps: dedupe(fdb.quest_steps, "quest_step", d, |s| s.id.clone()),
        item_sources: dedupe(fdb.item_sources, "item_source", d, |s| (s.item, s.from)),
        spawns,
        zones: dedupe(zones, "zone", d, |z| z.ui_map),
        areas: dedupe(forever.areas, "area", d, |a| a.id),
        factions: dedupe(forever.factions, "faction", d, |f| f.id),
        maps: dedupe(forever.maps, "map", d, |m| m.id),
    };
    add_fallback_loot(&mut catalog, loot.sources);
    Assembled {
        catalog,
        dropped_duplicates: drops,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wowbot_domain::{
        ChanceTenths, ClientBuild, EffectTrigger, ForeverDbVersion, GameObject, Hundredths,
        IconFileId, ItemDbCommit, ItemEffectLine, ItemId, ItemSource, ItemStats, MapFrame, MapId,
        Money, Npc, NpcId, ObjectId, Quality, SourceRef, Spawn, SpawnKind, SpellId, StatKey,
        StatsSource, UiMapId,
    };

    use crate::records::{
        ClientItemClass, ClientItemEffect, ClientItemRow, ClientSpell, ClientSpellEffect,
        EraClientTables, FdbItem, ForeverClientTables, ForeverDbData, ItemDbData, LootData,
        PolestarItem,
    };

    struct Inputs {
        fdb: ForeverDbData,
        items: ItemDbData,
        forever: ForeverClientTables,
        era: EraClientTables,
        loot: LootData,
    }

    impl Inputs {
        fn run(self) -> Assembled {
            assemble(self.fdb, self.items, self.forever, self.era, self.loot)
        }
    }

    fn build(s: &str) -> ClientBuild {
        ClientBuild::parse(s).unwrap()
    }

    fn fixture() -> Inputs {
        Inputs {
            fdb: ForeverDbData {
                version: ForeverDbVersion("2026.12.1".into()),
                client_build: build("1.60.1.71346"),
                items: vec![],
                npcs: vec![],
                objects: vec![],
                quests: vec![],
                quest_starts: vec![],
                quest_ends: vec![],
                quest_objectives: vec![],
                quest_prereqs: vec![],
                quest_rewards: vec![],
                quest_steps: vec![],
                item_sources: vec![],
                spawns: vec![],
                map_frames: vec![],
            },
            items: ItemDbData {
                commit: ItemDbCommit("a0e7745a0a2c07dce88ecc27cc72df2747655854".into()),
                base: vec![],
                forever: vec![],
            },
            forever: ForeverClientTables {
                build: build("1.60.1.71346"),
                items: vec![],
                item_classes: vec![],
                effects: vec![],
                spell_names: vec![],
                spells: vec![],
                icon_files: vec![],
                zones: vec![],
                maps: vec![],
                areas: vec![],
                factions: vec![],
            },
            era: EraClientTables {
                build: build("1.15.9.71313"),
                items: vec![],
                effects: vec![],
                spell_names: vec![],
                spells: vec![],
            },
            loot: LootData {
                origin: "pfQuest@test".into(),
                sources: vec![],
            },
        }
    }

    fn fdb_item(id: u32, name: &str) -> FdbItem {
        FdbItem {
            id: ItemId::new(id),
            name: Some(name.into()),
            quest_item: false,
        }
    }

    fn pitem(id: u32, ilvl: u16, values: Vec<(StatKey, Hundredths)>) -> PolestarItem {
        PolestarItem {
            id: ItemId::new(id),
            inventory_type: 17,
            item_level: ilvl,
            required_level: 52,
            quality: Quality::Epic,
            class_id: 2,
            subclass_id: 8,
            stats: ItemStats {
                values,
                ..ItemStats::default()
            },
        }
    }

    fn row(id: u32, ilvl: u16, sell: u64) -> ClientItemRow {
        ClientItemRow {
            id: ItemId::new(id),
            inventory_type: 5,
            item_level: ilvl,
            required_level: 10,
            quality: Some(Quality::Uncommon),
            bonding: None,
            sell_price: Money(sell),
            flavour: None,
            starts_quest: None,
        }
    }

    fn effect(item: u32, trigger_type: u8, spell: u32) -> ClientItemEffect {
        ClientItemEffect {
            item: ItemId::new(item),
            trigger_type,
            spell: SpellId::new(spell),
        }
    }

    fn item(a: &Assembled, id: u32) -> &wowbot_domain::Item {
        a.catalog
            .items
            .iter()
            .find(|i| i.id == ItemId::new(id))
            .unwrap()
    }

    fn npc_spawn(id: u32, n: u32, x: f64, y: f64) -> Spawn {
        Spawn {
            kind: SpawnKind::Npc,
            entity_id: id,
            n,
            map: MapId::new(1),
            x,
            y,
            z: None,
            location: None,
        }
    }

    #[test]
    fn forever_stats_replace_base_stats() {
        let mut i = fixture();
        i.fdb.items = vec![fdb_item(647, "Destiny")];
        i.items.base = vec![pitem(647, 57, vec![(StatKey::Sta, Hundredths(500))])];
        i.items.forever = vec![pitem(647, 60, vec![(StatKey::Str, Hundredths(1000))])];
        let a = i.run();
        let d = item(&a, 647);
        assert_eq!(
            d.stats.as_ref().unwrap().values,
            vec![(StatKey::Str, Hundredths(1000))]
        );
        assert_eq!(d.stats_source, StatsSource::Forever);
        assert_eq!(d.item_level, Some(60));
    }

    #[test]
    fn base_stats_used_when_forever_has_none() {
        let mut i = fixture();
        i.fdb.items = vec![fdb_item(647, "Destiny")];
        i.items.base = vec![pitem(647, 57, vec![(StatKey::Sta, Hundredths(500))])];
        let a = i.run();
        let d = item(&a, 647);
        assert_eq!(
            d.stats.as_ref().unwrap().values,
            vec![(StatKey::Sta, Hundredths(500))]
        );
        assert_eq!(d.stats_source, StatsSource::Era);
        assert_eq!(
            (d.inventory_type, d.class_id, d.subclass_id),
            (17, Some(2), Some(8))
        );
    }

    #[test]
    fn item_known_only_to_forever_db_is_kept_with_name_only() {
        // Review Focus 3
        let mut i = fixture();
        i.fdb.items = vec![fdb_item(999_999, "Mystery")];
        let a = i.run();
        let it = item(&a, 999_999);
        assert_eq!(it.name.as_deref(), Some("Mystery"));
        assert_eq!(it.stats_source, StatsSource::None);
        assert_eq!(it.inventory_type, 0);
        assert!(it.stats.is_none() && it.icon.is_none() && it.effects.is_empty());
        assert!(it.item_level.is_none() && it.sell_price.is_none());
    }

    #[test]
    fn client_fields_prefer_forever_then_era() {
        let mut i = fixture();
        i.fdb.items = vec![fdb_item(1, "A"), fdb_item(2, "B")];
        i.forever.items = vec![row(1, 20, 100)];
        i.forever.item_classes = vec![ClientItemClass {
            id: ItemId::new(2),
            class_id: 4,
            subclass_id: 1,
            icon_file: None,
        }];
        i.era.items = vec![row(1, 19, 50), row(2, 30, 70)];
        let a = i.run();
        let one = item(&a, 1);
        assert_eq!(
            (one.sell_price, one.item_level),
            (Some(Money(100)), Some(20))
        );
        let two = item(&a, 2);
        assert_eq!(
            (two.sell_price, two.item_level),
            (Some(Money(70)), Some(30))
        );
        assert_eq!(
            (two.class_id, two.subclass_id, two.inventory_type),
            (Some(4), Some(1), 5)
        );
        assert_eq!(two.stats_source, StatsSource::None);
    }

    #[test]
    fn effects_use_forever_tables_only_when_forever_has_the_item() {
        let mut i = fixture();
        i.fdb.items = vec![fdb_item(1, "A"), fdb_item(2, "B")];
        i.forever.items = vec![row(1, 20, 1)];
        i.forever.effects = vec![
            effect(1, 2, 20),
            effect(1, 0, 30),
            effect(1, 1, 40),
            effect(1, 0, 50),
            effect(2, 0, 61),
        ];
        i.forever.spell_names = vec![
            (SpellId::new(20), "Fiery".into()),
            (SpellId::new(30), "Heal".into()),
            (SpellId::new(40), "Equip".into()),
            (SpellId::new(61), "ForeverOnly".into()),
        ];
        i.era.items = vec![row(2, 30, 1)];
        i.era.effects = vec![effect(2, 0, 60)];
        i.era.spell_names = vec![(SpellId::new(60), "EraSpell".into())];
        let a = i.run();
        let line = |n, trigger, spell, name: &str| ItemEffectLine {
            n,
            trigger,
            spell: SpellId::new(spell),
            spell_name: name.into(),
            description: None,
        };
        assert_eq!(
            item(&a, 1).effects,
            vec![
                line(1, EffectTrigger::Use, 30, "Heal"),
                line(2, EffectTrigger::ChanceOnHit, 20, "Fiery")
            ]
        );
        assert_eq!(
            item(&a, 2).effects,
            vec![line(1, EffectTrigger::Use, 60, "EraSpell")]
        );
    }

    #[test]
    fn effect_descriptions_fill_from_the_same_client_as_the_effect() {
        let spell = |id, text: &str| ClientSpell {
            id: SpellId::new(id),
            description: text.into(),
            duration_ms: Some(12_000),
            effects: vec![ClientSpellEffect {
                index: 0,
                min_hundredths: 20_000,
                max_hundredths: 20_000,
                period_ms: 0,
                chain_targets: 0,
            }],
        };
        let mut i = fixture();
        i.fdb.items = vec![fdb_item(1, "A"), fdb_item(2, "B")];
        i.forever.items = vec![row(1, 20, 1)];
        i.forever.effects = vec![effect(1, 2, 20), effect(1, 0, 21)];
        i.forever.spell_names = vec![
            (SpellId::new(20), "Destiny".into()),
            (SpellId::new(21), "Odd".into()),
        ];
        i.forever.spells = vec![
            spell(20, "Increases Strength by $s1 for $d."),
            spell(21, "Within $a1 yards."),
        ];
        i.era.items = vec![row(2, 30, 1)];
        i.era.effects = vec![effect(2, 0, 20)];
        i.era.spell_names = vec![(SpellId::new(20), "Destiny".into())];
        i.era.spells = vec![spell(20, "Era gives $s1.")];
        let a = i.run();
        let texts = |id| -> Vec<Option<String>> {
            item(&a, id)
                .effects
                .iter()
                .map(|e| e.description.clone())
                .collect()
        };
        assert_eq!(
            texts(1),
            vec![None, Some("Increases Strength by 200 for 12 sec.".into())]
        );
        assert_eq!(texts(2), vec![Some("Era gives 200.".into())]);
    }

    #[test]
    fn loot_fills_gaps_without_overriding_forever_db() {
        let src = |item, from, pct: Option<f64>| ItemSource {
            item: ItemId::new(item),
            from,
            chance: pct.and_then(ChanceTenths::from_percent),
        };
        let npc = |id| SourceRef::Npc(NpcId::new(id));
        let obj = |id| SourceRef::Object(ObjectId::new(id));
        let mut i = fixture();
        i.fdb.items = vec![fdb_item(1, "Cruel Barb"), fdb_item(2, "Letter")];
        i.fdb.npcs = vec![bare_npc(639), bare_npc(646)];
        i.fdb.objects = vec![GameObject {
            id: ObjectId::new(7),
            name: None,
            object_type: None,
        }];
        i.fdb.item_sources = vec![src(2, npc(639), Some(100.0))];
        i.loot.sources = vec![
            src(2, npc(639), Some(50.0)), // forever-db already has it: ignored
            src(1, npc(639), Some(20.0)), // gap: added
            src(1, obj(7), None),         // known object: added
            src(1, npc(999), Some(5.0)),  // unknown NPC: dropped
            src(1, obj(8), Some(5.0)),    // unknown object: dropped
            src(3, npc(639), Some(5.0)),  // unknown item: dropped
            src(1, SourceRef::Item(ItemId::new(2)), None), // not a drop: dropped
        ];
        let mut got = i.run().catalog.item_sources;
        got.sort_by_key(|s| (s.item, s.from));
        assert_eq!(
            got,
            vec![
                src(1, npc(639), Some(20.0)),
                src(1, obj(7), None),
                src(2, npc(639), Some(100.0)),
            ]
        );
    }

    fn bare_npc(id: u32) -> Npc {
        Npc {
            id: NpcId::new(id),
            name: None,
            subname: None,
            level_min: None,
            level_max: None,
            rank: None,
            faction_template: None,
        }
    }

    #[test]
    fn icon_resolves_through_manifest() {
        let mut i = fixture();
        i.fdb.items = vec![fdb_item(1, "A")];
        i.forever.item_classes = vec![ClientItemClass {
            id: ItemId::new(1),
            class_id: 7,
            subclass_id: 0,
            icon_file: Some(IconFileId::new(135_232)),
        }];
        i.forever.icon_files = vec![(IconFileId::new(135_232), "INV_Stone_06.blp".into())];
        let a = i.run();
        assert_eq!(item(&a, 1).icon.as_ref().unwrap().as_str(), "inv_stone_06");
    }

    #[test]
    fn spawns_get_locations_and_frames_become_named_zones() {
        let mut i = fixture();
        i.fdb.spawns = vec![npc_spawn(2, 1, 1480.5, -4405.5)];
        i.fdb.map_frames = vec![
            MapFrame {
                ui_map: UiMapId::new(1411),
                map: MapId::new(1),
                left: -1962.5,
                right: -7250.0,
                top: 1808.333,
                bottom: -1716.667,
            },
            MapFrame {
                ui_map: UiMapId::new(1412),
                map: MapId::new(1),
                left: 2479.167,
                right: -3675.0,
                top: 266.666,
                bottom: -3835.416,
            },
        ];
        i.forever.zones = vec![(UiMapId::new(1411), "Durotar".into())];
        let a = i.run();
        let loc = a.catalog.spawns[0].location.unwrap();
        assert_eq!(loc.ui_map, UiMapId::new(1411));
        assert_eq!(a.catalog.zones.len(), 1);
        assert_eq!(a.catalog.zones[0].name, "Durotar");
        assert_eq!(a.catalog.zones[0].map, MapId::new(1));
    }

    #[test]
    fn spawn_numbers_are_per_map() {
        // forever-db numbers spawns per (kind, id, map): npc 305 has n=1 on maps 0 and 1.
        let mut i = fixture();
        let mut other_map = npc_spawn(305, 1, -3850.0, -4403.5);
        other_map.map = MapId::new(0);
        i.fdb.spawns = vec![npc_spawn(305, 1, -9437.0, -1411.5), other_map];
        let a = i.run();
        assert_eq!(a.catalog.spawns.len(), 2);
        assert_eq!(a.dropped_duplicates.get("spawn"), None);
    }

    #[test]
    fn duplicate_keys_keep_first_and_are_counted() {
        // Review Focus 1
        let mut i = fixture();
        i.fdb.items = vec![fdb_item(25, "A"), fdb_item(25, "B")];
        i.fdb.spawns = vec![npc_spawn(2, 1, 0.0, 0.0), npc_spawn(2, 1, 5.0, 5.0)];
        let a = i.run();
        let item_25 = item(&a, 25);
        assert_eq!(item_25.name.as_deref(), Some("A"));
        assert_eq!(a.catalog.items.len(), 1);
        assert_eq!(a.catalog.spawns.len(), 1);
        assert!((a.catalog.spawns[0].x).abs() < f64::EPSILON);
        assert_eq!(a.dropped_duplicates.get("item"), Some(&1));
        assert_eq!(a.dropped_duplicates.get("spawn"), Some(&1));
        assert_eq!(a.dropped_duplicates.get("npc"), None);
    }
}
