//! One SQL query per relation kind, all returning the same columns.

use sqlx::{AssertSqlSafe, PgPool};
use wowbot_app::CatalogError;
use wowbot_domain::{
    ChanceTenths, EntityKind, EntityRef, EntryRole, PAGE_SIZE, Quality, Relation, RelationEntry,
    RelationKind, RelationPage,
};

use super::cat_err;

/// Columns every inner query returns, in order.
const COLUMNS: &str =
    "kind, id, name, quality, level_min, level_max, zone, chance_tenths, count, role";

const NPC_DROPS_ITEM: &str = "
    SELECT 'npc'::text, n.id, n.name, NULL::smallint, n.level_min, n.level_max, z.zone,
           s.chance_tenths, NULL::int, NULL::text
    FROM catalog.item_source s
    JOIN catalog.npc n ON n.id = s.source_id AND n.removed_run IS NULL
    LEFT JOIN catalog.spawn_zone z ON z.kind = 'npc' AND z.entity_id = n.id
    WHERE s.item_id = $1 AND s.kind = 'npc'";

const CONTAINED_IN: &str = "
    SELECT 'object'::text, o.id, o.name, NULL::smallint, NULL::smallint, NULL::smallint, z.zone,
           s.chance_tenths, NULL::int, NULL::text
    FROM catalog.item_source s
    JOIN catalog.object o ON o.id = s.source_id AND o.removed_run IS NULL
    LEFT JOIN catalog.spawn_zone z ON z.kind = 'object' AND z.entity_id = o.id
    WHERE s.item_id = $1 AND s.kind = 'object'
    UNION ALL
    SELECT 'item'::text, i.id, i.name, i.quality, NULL::smallint, NULL::smallint, NULL::text,
           s.chance_tenths, NULL::int, NULL::text
    FROM catalog.item_source s
    JOIN catalog.item i ON i.id = s.source_id AND i.removed_run IS NULL
    WHERE s.item_id = $1 AND s.kind = 'item'";

const REWARDED_BY: &str = "
    SELECT 'quest'::text, q.id, q.title, NULL::smallint, q.level, q.level, NULL::text,
           NULL::smallint, NULL::int, CASE WHEN r.kind = 'choice' THEN 'choice' END
    FROM catalog.quest_reward r
    JOIN catalog.quest q ON q.id = r.quest_id AND q.removed_run IS NULL
    WHERE r.entity_id = $1 AND r.kind IN ('item', 'choice')";

const STARTS_QUEST: &str = "
    SELECT 'quest'::text, q.id, q.title, NULL::smallint, q.level, q.level, NULL::text,
           NULL::smallint, NULL::int, NULL::text
    FROM catalog.quest q
    WHERE q.removed_run IS NULL
      AND (q.id = (SELECT starts_quest FROM catalog.item WHERE id = $1)
           OR q.id IN (SELECT quest_id FROM catalog.quest_start WHERE kind = 'item' AND entity_id = $1))";

const REWARDS: &str = "
    SELECT 'item'::text, i.id, i.name, i.quality, NULL::smallint, NULL::smallint, NULL::text,
           NULL::smallint, r.count, CASE WHEN r.kind = 'choice' THEN 'choice' END
    FROM catalog.quest_reward r
    JOIN catalog.item i ON i.id = r.entity_id AND i.removed_run IS NULL
    WHERE r.quest_id = $1 AND r.kind IN ('item', 'choice')";

const PARTIES: &str = "
    WITH p AS (
        SELECT kind, entity_id, bool_or(s) AS starts, bool_or(e) AS ends
        FROM (SELECT kind, entity_id, true AS s, false AS e FROM catalog.quest_start WHERE quest_id = $1
              UNION ALL
              SELECT kind, entity_id, false, true FROM catalog.quest_end WHERE quest_id = $1) x
        GROUP BY kind, entity_id)
    SELECT p.kind, p.entity_id, COALESCE(n.name, o.name, i.name), i.quality, n.level_min,
           n.level_max, z.zone, NULL::smallint, NULL::int,
           CASE WHEN p.starts AND p.ends THEN 'starts_and_ends'
                WHEN p.starts THEN 'starts' ELSE 'ends' END
    FROM p
    LEFT JOIN catalog.npc n ON p.kind = 'npc' AND n.id = p.entity_id AND n.removed_run IS NULL
    LEFT JOIN catalog.object o ON p.kind = 'object' AND o.id = p.entity_id AND o.removed_run IS NULL
    LEFT JOIN catalog.item i ON p.kind = 'item' AND i.id = p.entity_id AND i.removed_run IS NULL
    LEFT JOIN catalog.spawn_zone z ON z.kind = p.kind AND z.entity_id = p.entity_id
    WHERE n.id IS NOT NULL OR o.id IS NOT NULL OR i.id IS NOT NULL";

const REQUIRES: &str = "
    SELECT 'quest'::text, q.id, q.title, NULL::smallint, q.level, q.level, NULL::text,
           NULL::smallint, NULL::int, CASE WHEN p.breadcrumb THEN 'breadcrumb' END
    FROM catalog.quest_prereq p
    JOIN catalog.quest q ON q.id = p.pre_id AND q.removed_run IS NULL
    WHERE p.quest_id = $1";

/// Items dropped by (`npc`) or contained in (`object`) the parent.
fn holds(source_kind: &str) -> String {
    format!(
        "SELECT 'item'::text, i.id, i.name, i.quality, NULL::smallint, NULL::smallint, NULL::text,
                s.chance_tenths, NULL::int, NULL::text
         FROM catalog.item_source s
         JOIN catalog.item i ON i.id = s.item_id AND i.removed_run IS NULL
         WHERE s.kind = '{source_kind}' AND s.source_id = $1"
    )
}

/// Quests the parent (`npc` or `object`) starts or ends.
fn quests_of(party_kind: &str) -> String {
    format!(
        "SELECT 'quest'::text, q.id, q.title, NULL::smallint, q.level, q.level, NULL::text,
                NULL::smallint, NULL::int,
                CASE WHEN bool_or(x.s) AND bool_or(x.e) THEN 'starts_and_ends'
                     WHEN bool_or(x.s) THEN 'starts' ELSE 'ends' END
         FROM (SELECT quest_id, true AS s, false AS e FROM catalog.quest_start
               WHERE kind = '{party_kind}' AND entity_id = $1
               UNION ALL
               SELECT quest_id, false, true FROM catalog.quest_end
               WHERE kind = '{party_kind}' AND entity_id = $1) x
         JOIN catalog.quest q ON q.id = x.quest_id AND q.removed_run IS NULL
         GROUP BY q.id, q.title, q.level"
    )
}

const BY_CHANCE: &str = "chance_tenths DESC NULLS LAST, name, id";
const BY_LEVEL: &str = "level_min, name, id";
const BY_NAME: &str = "name, id";
const BY_ROLE: &str =
    "CASE role WHEN 'starts_and_ends' THEN 0 WHEN 'starts' THEN 1 ELSE 2 END, name, id";

/// The full query for a relation: rows of one page plus the total.
pub(super) fn relation_sql(rel: Relation) -> String {
    let (inner, order) = match rel.kind {
        RelationKind::DroppedBy => (NPC_DROPS_ITEM.to_owned(), BY_CHANCE),
        RelationKind::ContainedIn => (CONTAINED_IN.to_owned(), BY_CHANCE),
        RelationKind::RewardedBy => (REWARDED_BY.to_owned(), BY_LEVEL),
        RelationKind::StartsQuest => (STARTS_QUEST.to_owned(), BY_NAME),
        RelationKind::Rewards => (REWARDS.to_owned(), "role NULLS FIRST, name, id"),
        RelationKind::Parties => (PARTIES.to_owned(), BY_ROLE),
        RelationKind::Requires => (REQUIRES.to_owned(), BY_NAME),
        RelationKind::Drops => (holds("npc"), BY_CHANCE),
        RelationKind::Contains => (holds("object"), BY_CHANCE),
        RelationKind::Quests => (quests_of(rel.parent.kind().as_str()), BY_LEVEL),
    };
    format!(
        "SELECT r.*, count(*) OVER () AS total FROM ({inner}) AS r({COLUMNS})
         ORDER BY {order} LIMIT $2 OFFSET $3"
    )
}

type Row = (
    String,
    i32,
    Option<String>,
    Option<i16>,
    Option<i16>,
    Option<i16>,
    Option<String>,
    Option<i16>,
    Option<i32>,
    Option<String>,
    i64,
);

fn role(s: &str) -> Option<EntryRole> {
    Some(match s {
        "starts" => EntryRole::Starts,
        "ends" => EntryRole::Ends,
        "starts_and_ends" => EntryRole::StartsAndEnds,
        "choice" => EntryRole::Choice,
        "breadcrumb" => EntryRole::Breadcrumb,
        _ => return None,
    })
}

pub(super) fn quality(q: Option<i16>) -> Option<Quality> {
    q.and_then(|v| u8::try_from(v).ok())
        .and_then(|v| Quality::try_from(v).ok())
}

pub(super) fn small(v: Option<i16>) -> Option<u16> {
    v.and_then(|v| u16::try_from(v).ok())
}

fn entry(row: Row) -> Option<RelationEntry> {
    let (kind, id, name, q, lmin, lmax, zone, chance, count, role_s, _) = row;
    let Some(kind) = EntityKind::parse(&kind) else {
        tracing::warn!(kind, "unknown entity kind in relation row");
        return None;
    };
    let role = match role_s.as_deref() {
        None => None,
        Some(s) => {
            let Some(r) = role(s) else {
                tracing::warn!(role = s, "unknown role in relation row");
                return None;
            };
            Some(r)
        }
    };
    Some(RelationEntry {
        entity: EntityRef::new(kind, u32::try_from(id).ok()?),
        name,
        quality: quality(q),
        level_min: small(lmin),
        level_max: small(lmax),
        zone,
        chance: small(chance).map(ChanceTenths),
        count,
        role,
    })
}

/// The parent's name, or `None` when the parent does not exist.
pub(super) async fn parent_name(
    pool: &PgPool,
    parent: EntityRef,
) -> Result<Option<Option<String>>, CatalogError> {
    let (table, column) = match parent.kind() {
        EntityKind::Item => ("item", "name"),
        EntityKind::Quest => ("quest", "title"),
        EntityKind::Npc => ("npc", "name"),
        EntityKind::Object => ("object", "name"),
    };
    let sql = format!("SELECT {column} FROM catalog.{table} WHERE id = $1");
    sqlx::query_scalar::<_, Option<String>>(AssertSqlSafe(sql))
        .bind(id_param(parent))
        .fetch_optional(pool)
        .await
        .map_err(cat_err)
}

/// IDs are stored as `int`; IDs above `i32::MAX` cannot exist there.
pub(super) fn id_param(e: EntityRef) -> i32 {
    i32::try_from(e.id()).unwrap_or(-1)
}

/// One page of a relation, or `None` when the parent does not exist.
pub(super) async fn relation_page(
    pool: &PgPool,
    rel: Relation,
    page: u16,
) -> Result<Option<RelationPage>, CatalogError> {
    let Some(parent_name) = parent_name(pool, rel.parent).await? else {
        return Ok(None);
    };
    let rows: Vec<Row> = sqlx::query_as(AssertSqlSafe(relation_sql(rel)))
        .bind(id_param(rel.parent))
        .bind(i64::from(PAGE_SIZE))
        .bind(i64::from(page) * i64::from(PAGE_SIZE))
        .fetch_all(pool)
        .await
        .map_err(cat_err)?;
    let total = rows
        .first()
        .map_or(0, |r| u32::try_from(r.10).unwrap_or(u32::MAX));
    Ok(Some(RelationPage {
        relation: rel,
        parent_name,
        page,
        total,
        entries: rows.into_iter().filter_map(entry).collect(),
    }))
}
