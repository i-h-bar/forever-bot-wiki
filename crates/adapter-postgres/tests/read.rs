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
use wowbot_app::Catalog;
use wowbot_domain::{
    ChanceTenths, EntityRef, ItemId, ItemSource, Npc, NpcId, ObjectId, QuestId, Relation,
    RelationKind, RelationPage, SourceRef,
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
