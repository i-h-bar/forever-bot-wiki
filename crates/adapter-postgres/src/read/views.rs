//! Entity views: one row plus its parts and page 0 of every relation.

use sqlx::PgPool;
use wowbot_app::CatalogError;
use wowbot_domain::{
    AreaId, Bonding, EffectTrigger, EntityRef, GameObject, Hundredths, IconName, Item,
    ItemEffectLine, ItemId, ItemStats, ItemView, Money, Npc, NpcId, NpcRank, NpcView, ObjectId,
    ObjectView, ObjectiveKind, ObjectiveLine, Quest, QuestId, QuestStep, QuestView, Relation,
    RelationPage, RepLine, RequiredSkill, Side, SpawnLine, Spawns, SpellId, StatKey, StatsSource,
    WeaponDamage, relations_for,
};

use super::cat_err;
use super::relations::{quality, relation_page, small};

fn u8_of(v: Option<i16>) -> Option<u8> {
    v.and_then(|v| u8::try_from(v).ok())
}

fn u32_of(v: Option<i32>) -> Option<u32> {
    v.and_then(|v| u32::try_from(v).ok())
}

/// Page 0 of every non-empty relation of `parent`, in view order.
async fn relations(pool: &PgPool, parent: EntityRef) -> Result<Vec<RelationPage>, CatalogError> {
    let mut out = Vec::new();
    for &kind in relations_for(parent.kind()) {
        let Some(rel) = Relation::new(parent, kind) else {
            continue;
        };
        if let Some(p) = relation_page(pool, rel, 0).await?
            && p.total > 0
        {
            out.push(p);
        }
    }
    Ok(out)
}

#[derive(sqlx::FromRow)]
struct ItemRow {
    name: Option<String>,
    quest_item: bool,
    inventory_type: i16,
    item_level: Option<i16>,
    required_level: Option<i16>,
    quality: Option<i16>,
    class_id: Option<i16>,
    subclass_id: Option<i16>,
    bonding: Option<i16>,
    sell_price_copper: Option<i64>,
    flavour: Option<String>,
    starts_quest: Option<i32>,
    icon_name: Option<String>,
    stats_source: String,
    damage_min: Option<i32>,
    damage_max: Option<i32>,
    speed_ms: Option<i32>,
    is_unique: bool,
    class_mask: Option<i32>,
    required_skill_line: Option<i16>,
    required_skill_rank: Option<i16>,
    removed: bool,
}

fn stats_source(s: &str) -> StatsSource {
    match s {
        "forever" => StatsSource::Forever,
        "era" => StatsSource::Era,
        _ => StatsSource::None,
    }
}

fn effect_trigger(s: &str) -> Option<EffectTrigger> {
    match s {
        "use" => Some(EffectTrigger::Use),
        "chance_on_hit" => Some(EffectTrigger::ChanceOnHit),
        _ => None,
    }
}

async fn item_stats(pool: &PgPool, key: i32, r: &ItemRow) -> Result<ItemStats, CatalogError> {
    let rows: Vec<(String, i32)> =
        sqlx::query_as("SELECT stat, hundredths FROM catalog.item_stat WHERE item_id = $1")
            .bind(key)
            .fetch_all(pool)
            .await
            .map_err(cat_err)?;
    let mut values: Vec<(StatKey, Hundredths)> = rows
        .into_iter()
        .filter_map(|(k, v)| {
            let key = StatKey::from_key(&k);
            if key.is_none() {
                tracing::warn!(stat = k, "unknown stat key in catalog");
            }
            key.map(|key| (key, Hundredths(v)))
        })
        .collect();
    values.sort();
    let weapon = match (
        u32_of(r.damage_min),
        u32_of(r.damage_max),
        u32_of(r.speed_ms),
    ) {
        (Some(min), Some(max), Some(speed_ms)) => Some(WeaponDamage { min, max, speed_ms }),
        _ => None,
    };
    let required_skill = match (small(r.required_skill_line), small(r.required_skill_rank)) {
        (Some(line), Some(rank)) => Some(RequiredSkill { line, rank }),
        _ => None,
    };
    Ok(ItemStats {
        values,
        weapon,
        unique: r.is_unique,
        class_mask: r.class_mask.and_then(|m| u32::try_from(m).ok()),
        required_skill,
    })
}

async fn item_effects(pool: &PgPool, key: i32) -> Result<Vec<ItemEffectLine>, CatalogError> {
    let rows: Vec<(i16, String, i32, String, Option<String>)> = sqlx::query_as(
        "SELECT n, trigger, spell_id, spell_name, description FROM catalog.item_effect_line
         WHERE item_id = $1 ORDER BY n",
    )
    .bind(key)
    .fetch_all(pool)
    .await
    .map_err(cat_err)?;
    Ok(rows
        .into_iter()
        .filter_map(|(n, trigger, spell, spell_name, description)| {
            Some(ItemEffectLine {
                n: u8::try_from(n).ok()?,
                trigger: effect_trigger(&trigger)?,
                spell: SpellId::new(u32::try_from(spell).ok()?),
                spell_name,
                description,
            })
        })
        .collect())
}

pub(super) async fn item_view(pool: &PgPool, id: ItemId) -> Result<Option<ItemView>, CatalogError> {
    let key = i32::try_from(id.get()).unwrap_or(-1);
    let Some(r): Option<ItemRow> = sqlx::query_as(
        "SELECT name, quest_item, inventory_type, item_level, required_level, quality, class_id,
                subclass_id, bonding, sell_price_copper, flavour, starts_quest, icon_name,
                stats_source, damage_min, damage_max, speed_ms, is_unique, class_mask,
                required_skill_line, required_skill_rank, removed_run IS NOT NULL AS removed
         FROM catalog.item WHERE id = $1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(cat_err)?
    else {
        return Ok(None);
    };
    let source = stats_source(&r.stats_source);
    let stats = if source == StatsSource::None {
        None
    } else {
        Some(item_stats(pool, key, &r).await?)
    };
    let effects = item_effects(pool, key).await?;
    let item = Item {
        id,
        name: r.name,
        quest_item: r.quest_item,
        inventory_type: u8::try_from(r.inventory_type).unwrap_or_default(),
        item_level: small(r.item_level),
        required_level: u8_of(r.required_level),
        quality: quality(r.quality),
        class_id: u8_of(r.class_id),
        subclass_id: u8_of(r.subclass_id),
        bonding: u8_of(r.bonding).and_then(|b| Bonding::try_from(b).ok()),
        sell_price: r
            .sell_price_copper
            .and_then(|c| u64::try_from(c).ok())
            .map(Money),
        flavour: r.flavour,
        starts_quest: u32_of(r.starts_quest).map(QuestId::new),
        icon: r.icon_name.as_deref().and_then(IconName::from_file_name),
        stats,
        stats_source: source,
        effects,
    };
    let relations = relations(pool, EntityRef::Item(id)).await?;
    Ok(Some(ItemView {
        item,
        removed: r.removed,
        relations,
    }))
}

#[derive(sqlx::FromRow)]
struct QuestRow {
    title: Option<String>,
    level: Option<i16>,
    min_level: Option<i16>,
    races: i64,
    classes: i32,
    side: i16,
    xp: Option<i32>,
    money_copper: Option<i64>,
    quest_type: Option<i32>,
    zone_area: Option<i32>,
    repeatable: bool,
    zone: Option<String>,
    removed: bool,
}

fn objective_kind(s: &str) -> Option<ObjectiveKind> {
    Some(match s {
        "kill" => ObjectiveKind::Kill,
        "item" => ObjectiveKind::Item,
        "object" => ObjectiveKind::Object,
        "event" => ObjectiveKind::Event,
        "talk" => ObjectiveKind::Talk,
        _ => return None,
    })
}

const fn objective_target(kind: ObjectiveKind, id: u32) -> Option<EntityRef> {
    match kind {
        ObjectiveKind::Kill | ObjectiveKind::Talk => Some(EntityRef::Npc(NpcId::new(id))),
        ObjectiveKind::Item => Some(EntityRef::Item(ItemId::new(id))),
        ObjectiveKind::Object => Some(EntityRef::Object(ObjectId::new(id))),
        ObjectiveKind::Event => None,
    }
}

/// `kind, target, count, target name`.
type ObjectiveRow = (String, Option<i32>, Option<i32>, Option<String>);

pub(super) async fn quest_view(
    pool: &PgPool,
    id: QuestId,
) -> Result<Option<QuestView>, CatalogError> {
    let key = i32::try_from(id.get()).unwrap_or(-1);
    let Some(r): Option<QuestRow> = sqlx::query_as(
        "SELECT q.title, q.level, q.min_level, q.races, q.classes, q.side, q.xp, q.money_copper,
                q.quest_type, q.zone_area, q.repeatable, a.name AS zone,
                q.removed_run IS NOT NULL AS removed
         FROM catalog.quest q LEFT JOIN catalog.area a ON a.id = q.zone_area
         WHERE q.id = $1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(cat_err)?
    else {
        return Ok(None);
    };
    let objectives: Vec<ObjectiveRow> = sqlx::query_as(
        "SELECT o.kind, o.target, o.count,
                CASE o.kind WHEN 'item' THEN (SELECT name FROM catalog.item WHERE id = o.target)
                            WHEN 'object' THEN (SELECT name FROM catalog.object WHERE id = o.target)
                            WHEN 'event' THEN NULL
                            ELSE (SELECT name FROM catalog.npc WHERE id = o.target) END
         FROM catalog.quest_objective o WHERE o.quest_id = $1 ORDER BY o.n",
    )
    .bind(key)
    .fetch_all(pool)
    .await
    .map_err(cat_err)?;
    let objectives = objectives
        .into_iter()
        .filter_map(|(kind, target, count, name)| {
            let kind = objective_kind(&kind)?;
            Some(ObjectiveLine {
                kind,
                target: u32_of(target)
                    .filter(|&t| t != 0)
                    .and_then(|t| objective_target(kind, t)),
                name,
                count: u32_of(count),
            })
        })
        .collect();
    let reputation: Vec<(Option<String>, Option<i32>)> = sqlx::query_as(
        "SELECT f.name, r.count FROM catalog.quest_reward r
         LEFT JOIN catalog.faction f ON f.id = r.entity_id
         WHERE r.quest_id = $1 AND r.kind = 'rep' ORDER BY r.entity_id",
    )
    .bind(key)
    .fetch_all(pool)
    .await
    .map_err(cat_err)?;
    let steps: Vec<(String, i16, String, Option<String>)> = sqlx::query_as(
        "SELECT id, n, action, text FROM catalog.quest_step WHERE quest_id = $1 ORDER BY n",
    )
    .bind(key)
    .fetch_all(pool)
    .await
    .map_err(cat_err)?;
    let quest = Quest {
        id,
        title: r.title,
        level: small(r.level),
        min_level: small(r.min_level),
        races: u64::try_from(r.races).unwrap_or_default(),
        classes: u32::try_from(r.classes).unwrap_or_default(),
        side: u8_of(Some(r.side))
            .and_then(|s| Side::try_from(s).ok())
            .unwrap_or(Side::Both),
        xp: u32_of(r.xp),
        money: r
            .money_copper
            .and_then(|c| u64::try_from(c).ok())
            .map(Money),
        quest_type: u32_of(r.quest_type),
        zone_area: u32_of(r.zone_area).map(AreaId::new),
        repeatable: r.repeatable,
    };
    let relations = relations(pool, EntityRef::Quest(id)).await?;
    Ok(Some(QuestView {
        quest,
        zone: r.zone,
        objectives,
        reputation: reputation
            .into_iter()
            .map(|(faction, amount)| RepLine { faction, amount })
            .collect(),
        steps: steps
            .into_iter()
            .map(|(step_id, n, action, text)| QuestStep {
                id: step_id,
                quest: id,
                n: u16::try_from(n).unwrap_or_default(),
                action,
                text,
            })
            .collect(),
        removed: r.removed,
        relations,
    }))
}

/// `zone, x_pct, y_pct, total`.
type SpawnRow = (Option<String>, Option<f64>, Option<f64>, i64);

async fn spawns(pool: &PgPool, kind: &str, key: i32) -> Result<Spawns, CatalogError> {
    let rows: Vec<SpawnRow> = sqlx::query_as(
        "SELECT COALESCE(z.name, m.name), s.map_x_pct, s.map_y_pct, count(*) OVER ()
         FROM catalog.spawn s
         LEFT JOIN catalog.zone z ON z.ui_map_id = s.ui_map_id
         LEFT JOIN catalog.map m ON m.id = s.map_id
         WHERE s.kind = $1 AND s.entity_id = $2
         ORDER BY s.ui_map_id IS NULL, s.map_id, s.n
         LIMIT 3",
    )
    .bind(kind)
    .bind(key)
    .fetch_all(pool)
    .await
    .map_err(cat_err)?;
    let total = rows
        .first()
        .map_or(0, |r| u32::try_from(r.3).unwrap_or(u32::MAX));
    Ok(Spawns {
        total,
        shown: rows
            .into_iter()
            .map(|(zone, x_pct, y_pct, _)| SpawnLine { zone, x_pct, y_pct })
            .collect(),
    })
}

/// `name, subname, level_min, level_max, rank, faction_template, removed`.
type NpcRow = (
    Option<String>,
    Option<String>,
    Option<i16>,
    Option<i16>,
    Option<i16>,
    Option<i32>,
    bool,
);

pub(super) async fn npc_view(pool: &PgPool, id: NpcId) -> Result<Option<NpcView>, CatalogError> {
    let key = i32::try_from(id.get()).unwrap_or(-1);
    let row: Option<NpcRow> = sqlx::query_as(
        "SELECT name, subname, level_min, level_max, rank, faction_template,
                    removed_run IS NOT NULL
             FROM catalog.npc WHERE id = $1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(cat_err)?;
    let Some((name, subname, level_min, level_max, rank, faction_template, removed)) = row else {
        return Ok(None);
    };
    let npc = Npc {
        id,
        name,
        subname,
        level_min: small(level_min),
        level_max: small(level_max),
        rank: u8_of(rank).and_then(|r| NpcRank::try_from(r).ok()),
        faction_template: u32_of(faction_template),
    };
    Ok(Some(NpcView {
        npc,
        spawns: spawns(pool, "npc", key).await?,
        removed,
        relations: relations(pool, EntityRef::Npc(id)).await?,
    }))
}

pub(super) async fn object_view(
    pool: &PgPool,
    id: ObjectId,
) -> Result<Option<ObjectView>, CatalogError> {
    let key = i32::try_from(id.get()).unwrap_or(-1);
    let row: Option<(Option<String>, Option<i32>, bool)> = sqlx::query_as(
        "SELECT name, object_type, removed_run IS NOT NULL FROM catalog.object WHERE id = $1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(cat_err)?;
    let Some((name, object_type, removed)) = row else {
        return Ok(None);
    };
    Ok(Some(ObjectView {
        object: GameObject {
            id,
            name,
            object_type: u32_of(object_type),
        },
        spawns: spawns(pool, "object", key).await?,
        removed,
        relations: relations(pool, EntityRef::Object(id)).await?,
    }))
}
