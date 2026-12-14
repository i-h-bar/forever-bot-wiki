//! The catalog fixture shared by the writer and reader tests.

use wowbot_domain::{
    AreaId, CatalogData, ChanceTenths, ClientBuild, EffectTrigger, FactionId, ForeverDbVersion,
    GameObject, Hundredths, IconName, Item, ItemDbCommit, ItemEffectLine, ItemId, ItemSource,
    ItemStats, Location, MapId, Money, NamedArea, NamedFaction, NamedMap, NamedZone, Npc, NpcId,
    NpcRank, ObjectId, ObjectiveKind, PrereqMode, Quality, Quest, QuestEnd, QuestId,
    QuestObjective, QuestParty, QuestPrereq, QuestReward, QuestStart, QuestStep, RewardKind, Side,
    SourceRef, SourceVersions, Spawn, SpawnKind, SpellId, StatKey, StatsSource, UiMapId,
    WeaponDamage,
};
use wowbot_ingest_core::ports::RunRecord;

pub const SHA: &str = "a0e7745a0a2c07dce88ecc27cc72df2747655854";

pub fn run() -> RunRecord {
    RunRecord {
        versions: Some(SourceVersions {
            forever_db: ForeverDbVersion("2026.12.1".into()),
            item_db: ItemDbCommit(SHA.into()),
        }),
        forever_db_client_build: Some(ClientBuild::parse("1.60.1.71346").unwrap()),
        wowf_build: Some(ClientBuild::parse("1.60.1.71346").unwrap()),
        era_build: Some(ClientBuild::parse("1.15.9.71313").unwrap()),
    }
}

pub fn npc(id: u32, name: &str) -> Npc {
    Npc {
        id: NpcId::new(id),
        name: Some(name.into()),
        subname: None,
        level_min: Some(10),
        level_max: Some(12),
        rank: Some(NpcRank::Elite),
        faction_template: Some(35),
    }
}

/// A small catalog with at least one row in every table.
pub fn catalog() -> CatalogData {
    let destiny = Item {
        name: Some("Destiny".into()),
        inventory_type: 17,
        item_level: Some(57),
        required_level: Some(52),
        quality: Some(Quality::Epic),
        class_id: Some(2),
        subclass_id: Some(8),
        sell_price: Some(Money(61_237)),
        icon: IconName::from_file_name("INV_Sword_23.blp"),
        stats: Some(ItemStats {
            values: vec![
                (StatKey::Str, Hundredths(1000)),
                (StatKey::Crit, Hundredths(57)),
            ],
            weapon: Some(WeaponDamage {
                min: 155,
                max: 233,
                speed_ms: 3600,
            }),
            unique: true,
            class_mask: Some(1),
            required_skill: None,
        }),
        stats_source: StatsSource::Forever,
        effects: vec![ItemEffectLine {
            n: 1,
            trigger: EffectTrigger::ChanceOnHit,
            spell: SpellId::new(17_152),
            spell_name: "Destiny".into(),
            description: Some("Increases Strength by 200 for 12 sec.".into()),
        }],
        ..Item::bare(ItemId::new(647))
    };
    let shortsword = Item {
        name: Some("Worn Shortsword".into()),
        ..Item::bare(ItemId::new(25))
    };
    let q = QuestId::new(2);
    CatalogData {
        items: vec![shortsword, destiny],
        npcs: vec![npc(5, "Five"), npc(6, "Six")],
        objects: vec![GameObject {
            id: ObjectId::new(31),
            name: Some("Old Lion Statue".into()),
            object_type: Some(2),
        }],
        quests: vec![Quest {
            id: q,
            title: Some("Sharptalon's Claw".into()),
            level: Some(30),
            min_level: Some(20),
            races: 8_589_934_770,
            classes: 0,
            side: Side::Horde,
            xp: Some(2450),
            money: None,
            quest_type: Some(0),
            zone_area: Some(AreaId::new(331)),
            repeatable: false,
        }],
        quest_starts: vec![QuestStart {
            quest: q,
            by: QuestParty::Item(ItemId::new(16_305)),
        }],
        quest_ends: vec![QuestEnd {
            quest: q,
            by: QuestParty::Npc(NpcId::new(12_696)),
        }],
        quest_objectives: vec![QuestObjective {
            quest: q,
            n: 1,
            kind: ObjectiveKind::Item,
            target: Some(182),
            count: Some(1),
        }],
        quest_prereqs: vec![QuestPrereq {
            quest: q,
            pre: QuestId::new(6383),
            mode: PrereqMode::Any,
            breadcrumb: false,
        }],
        quest_rewards: vec![
            QuestReward {
                quest: q,
                kind: RewardKind::Rep,
                id: 81,
                count: Some(-25),
            },
            QuestReward {
                quest: q,
                kind: RewardKind::Rep,
                id: 72,
                count: None,
            },
        ],
        quest_steps: vec![QuestStep {
            id: "2:s:1".into(),
            quest: q,
            n: 1,
            action: "accept".into(),
            text: Some("Go.".into()),
        }],
        item_sources: vec![
            ItemSource {
                item: ItemId::new(647),
                from: SourceRef::Npc(NpcId::new(5)),
                chance: ChanceTenths::from_percent(6.6),
            },
            ItemSource {
                item: ItemId::new(647),
                from: SourceRef::Npc(NpcId::new(6)),
                chance: None,
            },
        ],
        spawns: vec![Spawn {
            kind: SpawnKind::Npc,
            entity_id: 5,
            n: 1,
            map: MapId::new(1),
            x: 1480.5,
            y: -4405.5,
            z: None,
            location: Some(Location {
                ui_map: UiMapId::new(1411),
                x_pct: 46.2,
                y_pct: 9.3,
            }),
        }],
        zones: vec![NamedZone {
            ui_map: UiMapId::new(1411),
            map: MapId::new(1),
            name: "Durotar".into(),
        }],
        areas: vec![NamedArea {
            id: AreaId::new(331),
            name: "Ashenvale".into(),
        }],
        factions: vec![NamedFaction {
            id: FactionId::new(81),
            name: "Thunder Bluff".into(),
        }],
        maps: vec![NamedMap {
            id: MapId::new(1),
            name: "Kalimdor".into(),
        }],
    }
}

/// `catalog()` plus what the reader tests need: quest 2 started by NPC 5 and
/// item 16305 and ended by NPC 12696, rewarding item 647 as a choice; object
/// 31 containing item 647; NPC 6 spawning once without a zone (an instance).
pub fn view_catalog() -> CatalogData {
    let mut c = catalog();
    let q = QuestId::new(2);
    c.npcs.push(npc(12_696, "Senani Thunderheart"));
    c.items.push(Item {
        name: Some("Sharptalon's Claw".into()),
        ..Item::bare(ItemId::new(16_305))
    });
    c.quest_starts.push(QuestStart {
        quest: q,
        by: QuestParty::Npc(NpcId::new(5)),
    });
    c.quest_rewards.push(QuestReward {
        quest: q,
        kind: RewardKind::Choice,
        id: 647,
        count: Some(1),
    });
    c.item_sources.push(ItemSource {
        item: ItemId::new(647),
        from: SourceRef::Object(ObjectId::new(31)),
        chance: ChanceTenths::from_percent(25.0),
    });
    c.spawns.push(Spawn {
        kind: SpawnKind::Npc,
        entity_id: 6,
        n: 1,
        map: MapId::new(1),
        x: 0.0,
        y: 0.0,
        z: None,
        location: None,
    });
    c
}
