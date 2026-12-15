#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::fixture::{run, view_catalog};
use sqlx::PgPool;
use wowbot_adapter_postgres::PgReader;
use wowbot_app::{Catalog, Names};
use wowbot_domain::{
    Candidate, ChanceTenths, EntityRef, ItemId, ItemSource, Npc, NpcId, ObjectId, Quality, QuestId,
    Relation, RelationKind, RelationPage, SourceRef,
};
use wowbot_ingest_core::ports::CatalogWriter;

async fn seeded() -> common::TestDb {
    let db = common::test_db().await;
    db.catalog.apply(&view_catalog(), &run()).await.unwrap();
    db
}

async fn reader(db: &common::TestDb) -> PgReader {
    PgReader::connect(&db.bot_url).await.unwrap()
}

const fn item(id: u32) -> EntityRef {
    EntityRef::Item(ItemId::new(id))
}
const fn quest(id: u32) -> EntityRef {
    EntityRef::Quest(QuestId::new(id))
}
const fn npc(id: u32) -> EntityRef {
    EntityRef::Npc(NpcId::new(id))
}
const fn object(id: u32) -> EntityRef {
    EntityRef::Object(ObjectId::new(id))
}

async fn page(
    db: &common::TestDb,
    parent: EntityRef,
    kind: RelationKind,
    n: u16,
) -> Option<RelationPage> {
    let rel = Relation::new(parent, kind).unwrap();
    reader(db).await.relation_page(rel, n).await.unwrap()
}

fn entities(p: &RelationPage) -> Vec<String> {
    p.entries.iter().map(|e| e.entity.to_string()).collect()
}

#[tokio::test]
async fn data_version_reads_the_latest_applied_run() {
    let db = seeded().await;
    let v = reader(&db).await.data_version().await.unwrap().unwrap();
    assert_eq!(
        (v.forever_db.as_str(), v.client_build.as_str()),
        ("2026.12.1", "1.60.1.71346")
    );
}

#[tokio::test]
async fn data_version_is_none_before_any_run() {
    let db = common::test_db().await;
    assert!(reader(&db).await.data_version().await.unwrap().is_none());
}

#[tokio::test]
async fn dropped_by_orders_by_chance_with_zone_and_levels() {
    let db = seeded().await;
    let p = page(&db, item(647), RelationKind::DroppedBy, 0)
        .await
        .unwrap();
    assert_eq!(p.total, 2);
    assert_eq!(p.parent_name.as_deref(), Some("Destiny"));
    let e = &p.entries[0];
    assert_eq!(e.entity, npc(5));
    assert_eq!(e.name.as_deref(), Some("Five"));
    assert_eq!(
        (e.zone.as_deref(), e.chance, e.level_min, e.level_max),
        (Some("Durotar"), Some(ChanceTenths(66)), Some(10), Some(12))
    );
    assert_eq!(p.entries[1].zone.as_deref(), Some("Kalimdor"));
    assert_eq!(p.entries[1].chance, None);
}

#[tokio::test]
async fn every_relation_kind_answers_for_its_parent() {
    let db = seeded().await;
    let cases = [
        (item(647), RelationKind::ContainedIn, vec!["object:31"]),
        (item(647), RelationKind::RewardedBy, vec!["quest:2"]),
        (item(16_305), RelationKind::StartsQuest, vec!["quest:2"]),
        (quest(2), RelationKind::Rewards, vec!["item:647"]),
        (
            quest(2),
            RelationKind::Parties,
            vec!["npc:5", "item:16305", "npc:12696"],
        ),
        (quest(2), RelationKind::Requires, vec![]),
        (npc(5), RelationKind::Drops, vec!["item:647"]),
        (npc(5), RelationKind::Quests, vec!["quest:2"]),
        (npc(12_696), RelationKind::Quests, vec!["quest:2"]),
        (object(31), RelationKind::Contains, vec!["item:647"]),
    ];
    for (parent, kind, want) in cases {
        let p = page(&db, parent, kind, 0).await.unwrap();
        assert_eq!(entities(&p), want, "{parent} {kind:?}");
        assert_eq!(p.total as usize, want.len(), "{parent} {kind:?}");
    }
}

#[tokio::test]
async fn entry_roles_and_counts_are_filled() {
    use wowbot_domain::EntryRole;
    let db = seeded().await;
    let p = page(&db, quest(2), RelationKind::Parties, 0).await.unwrap();
    let roles: Vec<_> = p.entries.iter().map(|e| e.role).collect();
    assert_eq!(
        roles,
        [
            Some(EntryRole::Starts),
            Some(EntryRole::Starts),
            Some(EntryRole::Ends)
        ]
    );
    let r = page(&db, quest(2), RelationKind::Rewards, 0).await.unwrap();
    assert_eq!(
        (r.entries[0].role, r.entries[0].count),
        (Some(EntryRole::Choice), Some(1))
    );
    assert_eq!(r.entries[0].quality, Some(wowbot_domain::Quality::Epic));
    let q = page(&db, item(647), RelationKind::RewardedBy, 0)
        .await
        .unwrap();
    assert_eq!(
        (q.entries[0].level_min, q.entries[0].role),
        (Some(30), Some(EntryRole::Choice))
    );
}

#[tokio::test]
async fn removed_targets_drop_out_of_relations_but_parents_still_page() {
    let db = seeded().await;
    let mut c = view_catalog();
    c.npcs.retain(|n: &Npc| n.id.get() != 6);
    db.catalog.apply(&c, &run()).await.unwrap();
    let p = page(&db, item(647), RelationKind::DroppedBy, 0)
        .await
        .unwrap();
    assert_eq!(entities(&p), ["npc:5"]);
    assert!(page(&db, npc(6), RelationKind::Drops, 0).await.is_some());
}

#[tokio::test]
async fn unknown_parent_is_none_and_pages_past_the_end_are_empty() {
    let db = seeded().await;
    assert!(
        page(&db, item(424_242), RelationKind::DroppedBy, 0)
            .await
            .is_none()
    );
    let p = page(&db, item(647), RelationKind::DroppedBy, 5)
        .await
        .unwrap();
    assert_eq!(p.entries, []);
    assert_eq!(p.page, 5);
}

#[tokio::test]
async fn paging_splits_at_25() {
    let db = common::test_db().await;
    let mut c = view_catalog();
    for id in 100..130 {
        c.npcs.push(common::fixture::npc(id, &format!("Npc {id}")));
        c.item_sources.push(ItemSource {
            item: ItemId::new(647),
            from: SourceRef::Npc(NpcId::new(id)),
            chance: ChanceTenths::from_percent(1.0),
        });
    }
    db.catalog.apply(&c, &run()).await.unwrap();
    let p0 = page(&db, item(647), RelationKind::DroppedBy, 0)
        .await
        .unwrap();
    let p1 = page(&db, item(647), RelationKind::DroppedBy, 1)
        .await
        .unwrap();
    assert_eq!((p0.entries.len(), p1.entries.len()), (25, 7));
    assert_eq!((p0.total, p1.total), (32, 32));
}

#[tokio::test]
async fn bot_role_cannot_write() {
    let db = seeded().await;
    let pool = PgPool::connect(&db.bot_url).await.unwrap();
    assert!(
        sqlx::query("DELETE FROM catalog.item")
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("SELECT * FROM meta.ingest_runs")
            .execute(&pool)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn item_view_round_trips_destiny() {
    let db = seeded().await;
    let v = reader(&db)
        .await
        .item_view(ItemId::new(647))
        .await
        .unwrap()
        .unwrap();
    let want = view_catalog()
        .items
        .into_iter()
        .find(|i| i.id.get() == 647)
        .unwrap();
    assert_eq!(v.item, want);
    assert!(!v.removed);
    let kinds: Vec<_> = v.relations.iter().map(|r| r.relation.kind).collect();
    assert_eq!(
        kinds,
        [
            RelationKind::DroppedBy,
            RelationKind::ContainedIn,
            RelationKind::RewardedBy
        ]
    );
}

#[tokio::test]
async fn item_without_stats_round_trips() {
    let db = seeded().await;
    let v = reader(&db)
        .await
        .item_view(ItemId::new(25))
        .await
        .unwrap()
        .unwrap();
    let want = view_catalog()
        .items
        .into_iter()
        .find(|i| i.id.get() == 25)
        .unwrap();
    assert_eq!(v.item, want);
    assert_eq!(v.relations, []);
}

#[tokio::test]
async fn quest_view_has_zone_objectives_reputation_and_steps() {
    let db = seeded().await;
    let v = reader(&db)
        .await
        .quest_view(QuestId::new(2))
        .await
        .unwrap()
        .unwrap();
    let want = view_catalog().quests.into_iter().next().unwrap();
    assert_eq!(v.quest, want);
    assert_eq!(v.zone.as_deref(), Some("Ashenvale"));
    assert_eq!(v.objectives.len(), 1);
    assert_eq!(
        v.objectives[0].target,
        Some(EntityRef::Item(ItemId::new(182)))
    );
    assert_eq!(v.objectives[0].count, Some(1));
    let rep: Vec<_> = v
        .reputation
        .iter()
        .map(|r| (r.faction.as_deref(), r.amount))
        .collect();
    assert_eq!(rep, [(None, None), (Some("Thunder Bluff"), Some(-25))]);
    assert_eq!(v.steps[0].text.as_deref(), Some("Go."));
    let kinds: Vec<_> = v.relations.iter().map(|r| r.relation.kind).collect();
    assert_eq!(kinds, [RelationKind::Rewards, RelationKind::Parties]);
}

#[tokio::test]
async fn npc_view_shows_spawns_with_coordinates() {
    let db = seeded().await;
    let v = reader(&db)
        .await
        .npc_view(NpcId::new(5))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(v.npc, common::fixture::npc(5, "Five"));
    assert_eq!(v.spawns.total, 1);
    let s = &v.spawns.shown[0];
    assert_eq!(
        (s.zone.as_deref(), s.x_pct, s.y_pct),
        (Some("Durotar"), Some(46.2), Some(9.3))
    );
    let kinds: Vec<_> = v.relations.iter().map(|r| r.relation.kind).collect();
    assert_eq!(kinds, [RelationKind::Drops, RelationKind::Quests]);
}

#[tokio::test]
async fn instance_spawns_name_the_map_without_coordinates() {
    let db = seeded().await;
    let v = reader(&db)
        .await
        .npc_view(NpcId::new(6))
        .await
        .unwrap()
        .unwrap();
    let s = &v.spawns.shown[0];
    assert_eq!(
        (s.zone.as_deref(), s.x_pct, s.y_pct),
        (Some("Kalimdor"), None, None)
    );
}

#[tokio::test]
async fn object_view_lists_contents() {
    let db = seeded().await;
    let v = reader(&db)
        .await
        .object_view(ObjectId::new(31))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(v.object.name.as_deref(), Some("Old Lion Statue"));
    assert_eq!(v.spawns.total, 0);
    assert_eq!(v.relations[0].relation.kind, RelationKind::Contains);
    assert_eq!(entities(&v.relations[0]), ["item:647"]);
}

#[tokio::test]
async fn removed_entities_still_open_with_a_flag() {
    let db = seeded().await;
    let mut c = view_catalog();
    c.npcs.retain(|n: &Npc| n.id.get() != 6);
    db.catalog.apply(&c, &run()).await.unwrap();
    let v = reader(&db)
        .await
        .npc_view(NpcId::new(6))
        .await
        .unwrap()
        .unwrap();
    assert!(v.removed);
}

#[tokio::test]
async fn unknown_ids_are_none() {
    let db = seeded().await;
    let r = reader(&db).await;
    assert!(r.item_view(ItemId::new(424_242)).await.unwrap().is_none());
    assert!(r.quest_view(QuestId::new(424_242)).await.unwrap().is_none());
    assert!(r.npc_view(NpcId::new(424_242)).await.unwrap().is_none());
    assert!(
        r.object_view(ObjectId::new(424_242))
            .await
            .unwrap()
            .is_none()
    );
}

/// Reads the real local catalog: `BOT_DATABASE_URL=... cargo test --test read -- --ignored`.
#[tokio::test]
#[ignore = "needs a real ingested database in BOT_DATABASE_URL"]
async fn real_destiny_and_vancleef_views() {
    let url = std::env::var("BOT_DATABASE_URL").unwrap();
    let r = PgReader::connect(&url).await.unwrap();
    let d = r.item_view(ItemId::new(647)).await.unwrap().unwrap();
    let w = d.item.stats.as_ref().unwrap().weapon.unwrap();
    assert_eq!((w.min, w.max, w.speed_ms), (155, 233, 3600));
    let v = r.npc_view(NpcId::new(639)).await.unwrap().unwrap();
    println!(
        "Destiny relations: {:?}",
        d.relations
            .iter()
            .map(|p| (p.relation.kind, p.total))
            .collect::<Vec<_>>()
    );
    println!("VanCleef: {:?} spawns {:?}", v.npc.name, v.spawns);
    println!(
        "VanCleef relations: {:?}",
        v.relations
            .iter()
            .map(|p| (p.relation.kind, p.total))
            .collect::<Vec<_>>()
    );
    // forever-db has no dungeon spawns, so check an open-world NPC instead.
    let hogger = r.npc_view(NpcId::new(448)).await.unwrap().unwrap();
    println!("Hogger spawns {:?}", hogger.spawns);
    assert!(hogger.spawns.total > 0 && hogger.spawns.shown[0].x_pct.is_some());
    assert!(
        v.relations
            .iter()
            .any(|p| p.relation.kind == RelationKind::Drops && p.total > 0)
    );
}

async fn as_admin(db: &common::TestDb, sql: &'static str) {
    let pool = PgPool::connect(&db.admin_url).await.unwrap();
    sqlx::query(sql).execute(&pool).await.unwrap();
}

#[tokio::test]
async fn names_lists_live_named_entities() {
    let db = seeded().await;
    as_admin(&db, "UPDATE catalog.item SET removed_run = 1 WHERE id = 25").await;
    as_admin(&db, "UPDATE catalog.item SET name = ' ' WHERE id = 16305").await;
    let mut names = reader(&db).await.names().await.unwrap();
    names.sort();
    let want: Vec<(EntityRef, String)> = [
        (item(647), "Destiny"),
        (quest(2), "Sharptalon's Claw"),
        (npc(5), "Five"),
        (npc(6), "Six"),
        (npc(12_696), "Senani Thunderheart"),
        (object(31), "Old Lion Statue"),
    ]
    .map(|(e, n)| (e, n.to_owned()))
    .into();
    assert_eq!(names, want);
}

#[tokio::test]
async fn candidates_keep_order_and_skip_removed() {
    let db = seeded().await;
    as_admin(&db, "UPDATE catalog.item SET removed_run = 1 WHERE id = 25").await;
    let r = reader(&db).await;
    let got = r
        .candidates(&[quest(2), item(25), npc(5), item(647)])
        .await
        .unwrap();
    let blank = |entity, name: &str| Candidate {
        entity,
        name: name.to_owned(),
        quality: None,
        item_level: None,
        level_min: None,
        level_max: None,
        zone: None,
    };
    assert_eq!(
        got,
        [
            Candidate {
                level_min: Some(30),
                level_max: Some(30),
                ..blank(quest(2), "Sharptalon's Claw")
            },
            Candidate {
                level_min: Some(10),
                level_max: Some(12),
                zone: Some("Durotar".into()),
                ..blank(npc(5), "Five")
            },
            Candidate {
                quality: Some(Quality::Epic),
                item_level: Some(57),
                ..blank(item(647), "Destiny")
            },
        ]
    );
    assert_eq!(r.candidates(&[]).await.unwrap(), []);
}
