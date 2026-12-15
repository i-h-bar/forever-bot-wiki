//! Names for fuzzy search, and the details that tell namesakes apart.

use sqlx::PgPool;
use wowbot_app::CatalogError;
use wowbot_domain::{Candidate, EntityKind, EntityRef};

use super::cat_err;
use super::relations::{id_param, quality, small};

const NAMES: &str = "
    SELECT 'item', id, name FROM catalog.item WHERE removed_run IS NULL AND name ~ '\\S'
    UNION ALL
    SELECT 'quest', id, title FROM catalog.quest WHERE removed_run IS NULL AND title ~ '\\S'
    UNION ALL
    SELECT 'npc', id, name FROM catalog.npc WHERE removed_run IS NULL AND name ~ '\\S'
    UNION ALL
    SELECT 'object', id, name FROM catalog.object WHERE removed_run IS NULL AND name ~ '\\S'";

// OFFSET 0 stops Postgres merging the subquery into an ordinary join, which
// would work out spawn_zone for most of the spawn table (80 ms, not 1).
const CANDIDATES: &str = "
    SELECT w.kind, w.id, COALESCE(i.name, q.title, n.name, o.name), i.quality, i.item_level,
           COALESCE(n.level_min, q.level), COALESCE(n.level_max, q.level), z.zone
    FROM unnest($1::text[], $2::int[]) WITH ORDINALITY AS w (kind, id, n)
    LEFT JOIN catalog.item i ON w.kind = 'item' AND i.id = w.id AND i.removed_run IS NULL
    LEFT JOIN catalog.quest q ON w.kind = 'quest' AND q.id = w.id AND q.removed_run IS NULL
    LEFT JOIN catalog.npc n ON w.kind = 'npc' AND n.id = w.id AND n.removed_run IS NULL
    LEFT JOIN catalog.object o ON w.kind = 'object' AND o.id = w.id AND o.removed_run IS NULL
    LEFT JOIN LATERAL (
        SELECT zone FROM catalog.spawn_zone s WHERE s.kind = w.kind AND s.entity_id = w.id OFFSET 0
    ) z ON true
    WHERE COALESCE(i.name, q.title, n.name, o.name) IS NOT NULL
    ORDER BY w.n";

fn entity(kind: &str, id: i32) -> Option<EntityRef> {
    Some(EntityRef::new(
        EntityKind::parse(kind)?,
        u32::try_from(id).ok()?,
    ))
}

pub(super) async fn names(pool: &PgPool) -> Result<Vec<(EntityRef, String)>, CatalogError> {
    let rows: Vec<(String, i32, String)> = sqlx::query_as(NAMES)
        .fetch_all(pool)
        .await
        .map_err(cat_err)?;
    Ok(rows
        .into_iter()
        .filter_map(|(kind, id, name)| Some((entity(&kind, id)?, name)))
        .collect())
}

type Row = (
    String,
    i32,
    String,
    Option<i16>,
    Option<i16>,
    Option<i16>,
    Option<i16>,
    Option<String>,
);

pub(super) async fn candidates(
    pool: &PgPool,
    entities: &[EntityRef],
) -> Result<Vec<Candidate>, CatalogError> {
    let kinds: Vec<&str> = entities.iter().map(|e| e.kind().as_str()).collect();
    let ids: Vec<i32> = entities.iter().map(|&e| id_param(e)).collect();
    let rows: Vec<Row> = sqlx::query_as(CANDIDATES)
        .bind(kinds)
        .bind(ids)
        .fetch_all(pool)
        .await
        .map_err(cat_err)?;
    Ok(rows
        .into_iter()
        .filter_map(|(kind, id, name, q, item_level, min, max, zone)| {
            Some(Candidate {
                entity: entity(&kind, id)?,
                name,
                quality: quality(q),
                item_level: small(item_level),
                level_min: small(min),
                level_max: small(max),
                zone,
            })
        })
        .collect())
}
