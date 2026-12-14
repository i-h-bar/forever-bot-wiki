#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::too_many_lines
)]

mod common;

use sqlx::PgPool;
use wowbot_domain::{
    AreaId, CatalogData, ChanceTenths, ClientBuild, EffectTrigger, FactionId, ForeverDbVersion,
    GameObject, Hundredths, IconName, Item, ItemDbCommit, ItemEffectLine, ItemId, ItemSource,
    ItemStats, Location, MapId, Money, NamedArea, NamedFaction, NamedMap, NamedZone, Npc, NpcId,
    NpcRank, ObjectId, ObjectiveKind, PrereqMode, Quality, Quest, QuestEnd, QuestId,
    QuestObjective, QuestParty, QuestPrereq, QuestReward, QuestStart, QuestStep, RewardKind, Side,
    SourceRef, SourceVersions, Spawn, SpawnKind, SpellId, StatKey, StatsSource, UiMapId,
    WeaponDamage,
};
use wowbot_ingest_core::ports::{CatalogWriter, FailureReason, RunRecord, Stage};

const SHA: &str = "a0e7745a0a2c07dce88ecc27cc72df2747655854";

fn run() -> RunRecord {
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

fn npc(id: u32, name: &str) -> Npc {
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
fn catalog() -> CatalogData {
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

async fn col(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn setup() -> (common::TestDb, PgPool) {
    let db = common::test_db().await;
    let pool = PgPool::connect(&db.admin_url).await.unwrap();
    (db, pool)
}

#[tokio::test]
async fn first_apply_inserts_everything() {
    let (db, pool) = setup().await;
    let data = catalog();
    let s = db.catalog.apply(&data, &run()).await.unwrap();
    let counts = data.counts();
    assert_eq!(s.tables.len(), 18);
    for (table, t) in &s.tables {
        assert_eq!(t.inserted, counts.get(table), "{table}");
        assert_eq!(t.changed + t.removed + t.restored, 0, "{table}");
    }
    assert_eq!(counts.get("item_stat"), 2);
    let added = col(
        &pool,
        &format!(
            "select count(*) from meta.catalog_change where run_id = {} and change = 'added'",
            s.run_id
        ),
    )
    .await;
    assert_eq!(added, 6); // 2 items, 2 npcs, 1 object, 1 quest
    assert_eq!(col(&pool, "select count(*) from staging.item").await, 0);
    let races: i64 = sqlx::query_scalar("select races from catalog.quest where id = 2")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(races, 8_589_934_770);
    let (dmin, speed, src, icon): (Option<i32>, Option<i32>, String, Option<String>) =
        sqlx::query_as(
            "select damage_min, speed_ms, stats_source, icon_name from catalog.item where id = 647",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (dmin, speed, src.as_str(), icon.as_deref()),
        (Some(155), Some(3600), "forever", Some("inv_sword_23"))
    );
    let (ui, x): (Option<i32>, Option<f64>) =
        sqlx::query_as("select ui_map_id, map_x_pct from catalog.spawn")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((ui, x), (Some(1411), Some(46.2)));
}

#[tokio::test]
async fn identical_reapply_changes_nothing() {
    // Review Focus 4
    let (db, pool) = setup().await;
    let data = catalog();
    let first = db.catalog.apply(&data, &run()).await.unwrap();
    let second = db.catalog.apply(&data, &run()).await.unwrap();
    assert_ne!(first.run_id, second.run_id);
    assert!(
        second
            .tables
            .values()
            .all(|t| t.inserted + t.changed + t.removed + t.restored == 0)
    );
    assert_eq!(
        col(&pool, "select max(last_changed_run) from catalog.item").await,
        first.run_id
    );
    assert_eq!(
        col(
            &pool,
            &format!(
                "select count(*) from meta.catalog_change where run_id = {}",
                second.run_id
            )
        )
        .await,
        0
    );
}

#[tokio::test]
async fn changed_row_is_updated_and_logged() {
    let (db, pool) = setup().await;
    let mut data = catalog();
    db.catalog.apply(&data, &run()).await.unwrap();
    data.items[0].name = Some("Renamed Shortsword".into());
    data.items[1].stats.as_mut().unwrap().values[0].1 = Hundredths(1100);
    let second = db.catalog.apply(&data, &run()).await.unwrap();
    assert_eq!(second.tables["item"].changed, 1);
    assert_eq!(second.tables["item_stat"].changed, 1);
    assert_eq!(
        col(
            &pool,
            "select last_changed_run from catalog.item where id = 25"
        )
        .await,
        second.run_id
    );
    let change: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "select change from meta.catalog_change where run_id = {} and kind = 'item' and entity_id = 25",
        second.run_id
    )))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(change, "changed");
    assert_eq!(
        col(
            &pool,
            "select hundredths::bigint from catalog.item_stat where item_id = 647 and stat = 'str'"
        )
        .await,
        1100
    );
}

async fn change_of(pool: &PgPool, run_id: i64, kind: &str, id: i32) -> Option<String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "select change from meta.catalog_change where run_id = {run_id} and kind = '{kind}' and entity_id = {id}"
    )))
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn child_only_changes_mark_their_parent_changed() {
    let (db, pool) = setup().await;
    let mut data = catalog();
    let first = db.catalog.apply(&data, &run()).await.unwrap();
    data.items[1].stats.as_mut().unwrap().values[0].1 = Hundredths(1100); // item 647 stat
    data.spawns[0].x += 1.0; // npc 5 spawn
    data.quest_rewards.pop(); // quest 2 reward removed
    data.item_sources.push(ItemSource {
        item: ItemId::new(999),
        from: SourceRef::Npc(NpcId::new(5)),
        chance: None,
    }); // dangling item
    let second = db.catalog.apply(&data, &run()).await.unwrap();
    for (kind, id) in [("item", 647), ("npc", 5), ("quest", 2)] {
        assert_eq!(
            change_of(&pool, second.run_id, kind, id).await.as_deref(),
            Some("changed"),
            "{kind} {id}"
        );
        let sql = format!("select last_changed_run from catalog.{kind} where id = {id}");
        assert_eq!(col(&pool, &sql).await, second.run_id, "{kind} {id}");
    }
    assert_eq!(change_of(&pool, second.run_id, "item", 999).await, None);
    assert_eq!(change_of(&pool, second.run_id, "npc", 6).await, None);
    assert_eq!(
        col(
            &pool,
            "select last_changed_run from catalog.npc where id = 6"
        )
        .await,
        first.run_id
    );
    assert_eq!(second.tables["item"].changed, 0); // the item row itself did not change
}

#[tokio::test]
async fn missing_entity_is_soft_deleted_then_restored() {
    let (db, pool) = setup().await;
    let mut data = catalog();
    db.catalog.apply(&data, &run()).await.unwrap();
    let six = data.npcs.pop().unwrap();
    let second = db.catalog.apply(&data, &run()).await.unwrap();
    assert_eq!(second.tables["npc"].removed, 1);
    assert_eq!(
        col(&pool, "select removed_run from catalog.npc where id = 6").await,
        second.run_id
    );
    data.npcs.push(six);
    let third = db.catalog.apply(&data, &run()).await.unwrap();
    assert_eq!(
        (third.tables["npc"].restored, third.tables["npc"].changed),
        (1, 0)
    );
    assert_eq!(
        col(
            &pool,
            "select count(*) from catalog.npc where id = 6 and removed_run is null"
        )
        .await,
        1
    );
    let change: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "select change from meta.catalog_change where run_id = {} and kind = 'npc' and entity_id = 6",
        third.run_id
    )))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(change, "restored");
}

#[tokio::test]
async fn restored_row_with_new_values_logs_restored_once() {
    let (db, pool) = setup().await;
    let mut data = catalog();
    db.catalog.apply(&data, &run()).await.unwrap();
    let mut six = data.npcs.pop().unwrap();
    db.catalog.apply(&data, &run()).await.unwrap();
    six.name = Some("Six, renamed".into());
    data.npcs.push(six);
    let third = db.catalog.apply(&data, &run()).await.unwrap();
    assert_eq!(
        (third.tables["npc"].restored, third.tables["npc"].changed),
        (1, 1)
    );
    assert_eq!(
        col(
            &pool,
            &format!(
                "select count(*) from meta.catalog_change where run_id = {}",
                third.run_id
            )
        )
        .await,
        1
    );
}

#[tokio::test]
async fn spawns_with_the_same_number_on_two_maps_are_both_kept() {
    let (db, pool) = setup().await;
    let mut data = catalog();
    let mut other = data.spawns[0];
    other.map = MapId::new(0);
    other.location = None;
    data.spawns.push(other);
    let s = db.catalog.apply(&data, &run()).await.unwrap();
    assert_eq!(s.tables["spawn"].inserted, 2);
    assert_eq!(
        col(
            &pool,
            "select count(*) from catalog.spawn where kind = 'npc' and entity_id = 5 and n = 1"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn missing_child_rows_are_deleted() {
    let (db, pool) = setup().await;
    let mut data = catalog();
    db.catalog.apply(&data, &run()).await.unwrap();
    data.item_sources.pop();
    let second = db.catalog.apply(&data, &run()).await.unwrap();
    assert_eq!(second.tables["item_source"].removed, 1);
    assert_eq!(
        col(&pool, "select count(*) from catalog.item_source").await,
        1
    );
}

#[tokio::test]
async fn awkward_text_round_trips() {
    // Review Focus 2
    let (db, pool) = setup().await;
    let s = "Quote \" comma , back\\slash \\N new\nline 🐉 tab\t'single'";
    let mut data = catalog();
    data.items[0].name = Some(s.into());
    data.items[0].flavour = Some(s.into());
    db.catalog.apply(&data, &run()).await.unwrap();
    let (name, flavour): (String, String) =
        sqlx::query_as("select name, flavour from catalog.item where id = 25")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((name.as_str(), flavour.as_str()), (s, s));
}

#[tokio::test]
async fn failed_apply_leaves_catalog_untouched() {
    let (db, pool) = setup().await;
    let data = catalog();
    let first = db.catalog.apply(&data, &run()).await.unwrap();
    let mut bad = catalog();
    bad.items[0].name = Some("Should not land".into());
    bad.quest_steps.push(bad.quest_steps[0].clone()); // duplicate key: only possible by bypassing assemble
    assert!(db.catalog.apply(&bad, &run()).await.is_err());
    assert_eq!(
        col(
            &pool,
            "select count(*) from catalog.item where name = 'Should not land'"
        )
        .await,
        0
    );
    assert_eq!(
        col(&pool, "select max(last_changed_run) from catalog.item").await,
        first.run_id
    );
    assert_eq!(
        col(
            &pool,
            "select count(*) from meta.ingest_runs where outcome = 'applied'"
        )
        .await,
        1
    );
    assert_eq!(col(&pool, "select count(*) from staging.item").await, 0);
}

#[tokio::test]
async fn last_successful_reads_back_versions_and_counts() {
    let (db, _pool) = setup().await;
    assert_eq!(db.catalog.last_successful().await.unwrap(), None);
    let data = catalog();
    db.catalog.apply(&data, &run()).await.unwrap();
    let last = db.catalog.last_successful().await.unwrap().unwrap();
    assert_eq!(Some(last.versions), run().versions);
    assert_eq!(last.counts, data.counts());
}

#[tokio::test]
async fn record_failure_reports_first_occurrence_only() {
    let (db, pool) = setup().await;
    let reason = FailureReason {
        stage: Stage::Download,
        message: "wago.tools returned HTTP 500".into(),
    };
    let w = &db.catalog;
    assert!(w.record_failure(&run(), &reason, "fp-1").await.unwrap());
    // Not yet alerted (say the send failed): still reported as new.
    assert!(w.record_failure(&run(), &reason, "fp-1").await.unwrap());
    w.mark_alerted("fp-1").await.unwrap();
    w.mark_alerted("fp-1").await.unwrap();
    assert!(!w.record_failure(&run(), &reason, "fp-1").await.unwrap());
    assert!(
        w.record_failure(&RunRecord::default(), &reason, "fp-2")
            .await
            .unwrap()
    );
    w.clear_alerts().await.unwrap();
    assert!(w.record_failure(&run(), &reason, "fp-1").await.unwrap());
    let failed =
        "select count(*) from meta.ingest_runs where outcome = 'failed' and stage = 'download'";
    assert_eq!(col(&pool, failed).await, 5);
    assert_eq!(w.last_successful().await.unwrap(), None);
}
