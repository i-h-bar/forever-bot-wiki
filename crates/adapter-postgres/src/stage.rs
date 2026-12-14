//! Turning the catalog into typed column arrays for `UNNEST` staging loads:
//! no text escaping, so any string round-trips unchanged.

use std::fmt::Display;
use std::ops::Range;

use sqlx::Postgres;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use wowbot_domain::{
    CatalogData, Item, ItemStats, QuestParty, RequiredSkill, SourceRef, WeaponDamage,
};
use wowbot_ingest_core::error::WriteError;

/// One column's values.
pub enum Values {
    I16(Vec<Option<i16>>),
    I32(Vec<Option<i32>>),
    I64(Vec<Option<i64>>),
    F64(Vec<Option<f64>>),
    Bool(Vec<bool>),
    Text(Vec<Option<String>>),
}

impl Values {
    pub const fn pg_type(&self) -> &'static str {
        match self {
            Self::I16(_) => "int2",
            Self::I32(_) => "int4",
            Self::I64(_) => "int8",
            Self::F64(_) => "float8",
            Self::Bool(_) => "bool",
            Self::Text(_) => "text",
        }
    }

    pub const fn len(&self) -> usize {
        match self {
            Self::I16(v) => v.len(),
            Self::I32(v) => v.len(),
            Self::I64(v) => v.len(),
            Self::F64(v) => v.len(),
            Self::Bool(v) => v.len(),
            Self::Text(v) => v.len(),
        }
    }

    /// Binds rows `r` of this column as one array parameter.
    pub fn bind<'q>(
        &'q self,
        q: Query<'q, Postgres, PgArguments>,
        r: Range<usize>,
    ) -> Query<'q, Postgres, PgArguments> {
        match self {
            Self::I16(v) => q.bind(v.get(r).unwrap_or_default()),
            Self::I32(v) => q.bind(v.get(r).unwrap_or_default()),
            Self::I64(v) => q.bind(v.get(r).unwrap_or_default()),
            Self::F64(v) => q.bind(v.get(r).unwrap_or_default()),
            Self::Bool(v) => q.bind(v.get(r).unwrap_or_default()),
            Self::Text(v) => q.bind(v.get(r).unwrap_or_default()),
        }
    }
}

/// A table ready to stage.
pub struct Staged {
    pub table: &'static str,
    pub key: &'static [&'static str],
    pub entity: bool,
    pub cols: Vec<(&'static str, Values)>,
    /// For child tables: SQL for the parent entity's kind and id column.
    pub parent: Option<(&'static str, &'static str)>,
}

impl Staged {
    pub fn rows(&self) -> usize {
        self.cols.first().map_or(0, |(_, v)| v.len())
    }
}

type R<T> = Result<T, WriteError>;

/// Converts between integer widths, naming the column on overflow.
fn conv<U, T>(v: T, col: &str) -> R<U>
where
    T: TryInto<U> + Copy + Display,
{
    v.try_into()
        .map_err(|_| WriteError(format!("{col}: {v} does not fit the column")))
}

fn opt<U, T>(v: Option<T>, col: &str) -> R<Option<U>>
where
    T: TryInto<U> + Copy + Display,
{
    v.map(|v| conv(v, col)).transpose()
}

fn i16s<T>(rows: &[T], f: impl Fn(&T) -> R<Option<i16>>) -> R<Values> {
    rows.iter().map(f).collect::<R<Vec<_>>>().map(Values::I16)
}
fn i32s<T>(rows: &[T], f: impl Fn(&T) -> R<Option<i32>>) -> R<Values> {
    rows.iter().map(f).collect::<R<Vec<_>>>().map(Values::I32)
}
fn i64s<T>(rows: &[T], f: impl Fn(&T) -> R<Option<i64>>) -> R<Values> {
    rows.iter().map(f).collect::<R<Vec<_>>>().map(Values::I64)
}
fn f64s<T>(rows: &[T], f: impl Fn(&T) -> Option<f64>) -> Values {
    Values::F64(rows.iter().map(f).collect())
}
fn bools<T>(rows: &[T], f: impl Fn(&T) -> bool) -> Values {
    Values::Bool(rows.iter().map(f).collect())
}
fn texts<T>(rows: &[T], f: impl Fn(&T) -> Option<String>) -> Values {
    Values::Text(rows.iter().map(f).collect())
}

const fn entity(table: &'static str, cols: Vec<(&'static str, Values)>) -> Staged {
    Staged {
        table,
        key: &["id"],
        entity: true,
        cols,
        parent: None,
    }
}

/// Which entity a child table's rows belong to: (kind SQL, id column).
const fn parent_of(table: &str) -> Option<(&'static str, &'static str)> {
    match table.as_bytes() {
        b"item_stat" | b"item_effect_line" | b"item_source" => Some(("'item'", "item_id")),
        b"spawn" => Some(("kind", "entity_id")),
        b"quest_start" | b"quest_end" | b"quest_objective" | b"quest_prereq" | b"quest_reward"
        | b"quest_step" => Some(("'quest'", "quest_id")),
        _ => None,
    }
}

const fn child(
    table: &'static str,
    key: &'static [&'static str],
    cols: Vec<(&'static str, Values)>,
) -> Staged {
    Staged {
        table,
        key,
        entity: false,
        cols,
        parent: parent_of(table),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one flat column list per table reads best"
)]
fn items(rows: &[Item]) -> R<Staged> {
    const fn stats(i: &Item) -> Option<&ItemStats> {
        i.stats.as_ref()
    }
    fn weapon(i: &Item) -> Option<WeaponDamage> {
        stats(i).and_then(|s| s.weapon)
    }
    fn skill(i: &Item) -> Option<RequiredSkill> {
        stats(i).and_then(|s| s.required_skill)
    }
    Ok(entity(
        "item",
        vec![
            ("id", i32s(rows, |i| conv(i.id.get(), "item.id").map(Some))?),
            ("name", texts(rows, |i| i.name.clone())),
            ("quest_item", bools(rows, |i| i.quest_item)),
            (
                "inventory_type",
                i16s(rows, |i| Ok(Some(i16::from(i.inventory_type))))?,
            ),
            (
                "item_level",
                i16s(rows, |i| opt(i.item_level, "item.item_level"))?,
            ),
            (
                "required_level",
                i16s(rows, |i| Ok(i.required_level.map(i16::from)))?,
            ),
            (
                "quality",
                i16s(rows, |i| Ok(i.quality.map(|q| i16::from(q as u8))))?,
            ),
            ("class_id", i16s(rows, |i| Ok(i.class_id.map(i16::from)))?),
            (
                "subclass_id",
                i16s(rows, |i| Ok(i.subclass_id.map(i16::from)))?,
            ),
            (
                "bonding",
                i16s(rows, |i| Ok(i.bonding.map(|b| i16::from(b as u8))))?,
            ),
            (
                "sell_price_copper",
                i64s(rows, |i| {
                    opt(
                        i.sell_price.map(wowbot_domain::Money::copper),
                        "item.sell_price",
                    )
                })?,
            ),
            ("flavour", texts(rows, |i| i.flavour.clone())),
            (
                "starts_quest",
                i32s(rows, |i| {
                    opt(
                        i.starts_quest.map(wowbot_domain::QuestId::get),
                        "item.starts_quest",
                    )
                })?,
            ),
            (
                "icon_name",
                texts(rows, |i| i.icon.as_ref().map(|n| n.as_str().to_owned())),
            ),
            (
                "stats_source",
                texts(rows, |i| Some(i.stats_source.as_str().to_owned())),
            ),
            (
                "damage_min",
                i32s(rows, |i| opt(weapon(i).map(|w| w.min), "item.damage_min"))?,
            ),
            (
                "damage_max",
                i32s(rows, |i| opt(weapon(i).map(|w| w.max), "item.damage_max"))?,
            ),
            (
                "speed_ms",
                i32s(rows, |i| {
                    opt(weapon(i).map(|w| w.speed_ms), "item.speed_ms")
                })?,
            ),
            (
                "is_unique",
                bools(rows, |i| stats(i).is_some_and(|s| s.unique)),
            ),
            (
                "class_mask",
                i32s(rows, |i| {
                    opt(stats(i).and_then(|s| s.class_mask), "item.class_mask")
                })?,
            ),
            (
                "required_skill_line",
                i16s(rows, |i| {
                    opt(skill(i).map(|s| s.line), "item.required_skill_line")
                })?,
            ),
            (
                "required_skill_rank",
                i16s(rows, |i| {
                    opt(skill(i).map(|s| s.rank), "item.required_skill_rank")
                })?,
            ),
        ],
    ))
}

fn item_stats(items: &[Item]) -> R<Staged> {
    let rows: Vec<(u32, &str, i32)> = items
        .iter()
        .flat_map(|i| {
            i.stats.iter().flat_map(move |s| {
                s.values
                    .iter()
                    .map(move |(k, v)| (i.id.get(), k.key(), v.get()))
            })
        })
        .collect();
    Ok(child(
        "item_stat",
        &["item_id", "stat"],
        vec![
            (
                "item_id",
                i32s(&rows, |r| conv(r.0, "item_stat.item_id").map(Some))?,
            ),
            ("stat", texts(&rows, |r| Some(r.1.to_owned()))),
            ("hundredths", i32s(&rows, |r| Ok(Some(r.2)))?),
        ],
    ))
}

fn item_effects(items: &[Item]) -> R<Staged> {
    let rows: Vec<_> = items
        .iter()
        .flat_map(|i| i.effects.iter().map(move |e| (i.id.get(), e)))
        .collect();
    Ok(child(
        "item_effect_line",
        &["item_id", "n"],
        vec![
            (
                "item_id",
                i32s(&rows, |r| conv(r.0, "item_effect_line.item_id").map(Some))?,
            ),
            ("n", i16s(&rows, |r| Ok(Some(i16::from(r.1.n))))?),
            (
                "trigger",
                texts(&rows, |r| Some(r.1.trigger.as_str().to_owned())),
            ),
            (
                "spell_id",
                i32s(&rows, |r| {
                    conv(r.1.spell.get(), "item_effect_line.spell_id").map(Some)
                })?,
            ),
            ("spell_name", texts(&rows, |r| Some(r.1.spell_name.clone()))),
            ("description", texts(&rows, |r| r.1.description.clone())),
        ],
    ))
}

fn party_cols(table: &'static str, rows: &[(u32, QuestParty)]) -> R<Staged> {
    Ok(child(
        table,
        &["quest_id", "kind", "entity_id"],
        vec![
            ("quest_id", i32s(rows, |r| conv(r.0, "quest_id").map(Some))?),
            ("kind", texts(rows, |r| Some(r.1.kind().to_owned()))),
            (
                "entity_id",
                i32s(rows, |r| conv(r.1.entity_id(), "entity_id").map(Some))?,
            ),
        ],
    ))
}

/// Every catalog table, entity tables first.
#[expect(
    clippy::too_many_lines,
    reason = "one flat column list per table reads best"
)]
pub fn stage_all(d: &CatalogData) -> R<Vec<Staged>> {
    let npcs = &d.npcs;
    let objects = &d.objects;
    let quests = &d.quests;
    let starts: Vec<_> = d
        .quest_starts
        .iter()
        .map(|s| (s.quest.get(), s.by))
        .collect();
    let ends: Vec<_> = d.quest_ends.iter().map(|s| (s.quest.get(), s.by)).collect();
    let objs = &d.quest_objectives;
    let pre = &d.quest_prereqs;
    let rew = &d.quest_rewards;
    let steps = &d.quest_steps;
    let src = &d.item_sources;
    let sp = &d.spawns;
    let source_kind = |s: SourceRef| s.kind().to_owned();
    Ok(vec![
        items(&d.items)?,
        entity(
            "npc",
            vec![
                ("id", i32s(npcs, |n| conv(n.id.get(), "npc.id").map(Some))?),
                ("name", texts(npcs, |n| n.name.clone())),
                ("subname", texts(npcs, |n| n.subname.clone())),
                (
                    "level_min",
                    i16s(npcs, |n| opt(n.level_min, "npc.level_min"))?,
                ),
                (
                    "level_max",
                    i16s(npcs, |n| opt(n.level_max, "npc.level_max"))?,
                ),
                (
                    "rank",
                    i16s(npcs, |n| Ok(n.rank.map(|r| i16::from(r as u8))))?,
                ),
                (
                    "faction_template",
                    i32s(npcs, |n| opt(n.faction_template, "npc.faction_template"))?,
                ),
            ],
        ),
        entity(
            "object",
            vec![
                (
                    "id",
                    i32s(objects, |o| conv(o.id.get(), "object.id").map(Some))?,
                ),
                ("name", texts(objects, |o| o.name.clone())),
                (
                    "object_type",
                    i32s(objects, |o| opt(o.object_type, "object.object_type"))?,
                ),
            ],
        ),
        entity(
            "quest",
            vec![
                (
                    "id",
                    i32s(quests, |q| conv(q.id.get(), "quest.id").map(Some))?,
                ),
                ("title", texts(quests, |q| q.title.clone())),
                ("level", i16s(quests, |q| opt(q.level, "quest.level"))?),
                (
                    "min_level",
                    i16s(quests, |q| opt(q.min_level, "quest.min_level"))?,
                ),
                (
                    "races",
                    i64s(quests, |q| conv(q.races, "quest.races").map(Some))?,
                ),
                (
                    "classes",
                    i32s(quests, |q| conv(q.classes, "quest.classes").map(Some))?,
                ),
                ("side", i16s(quests, |q| Ok(Some(i16::from(q.side as u8))))?),
                ("xp", i32s(quests, |q| opt(q.xp, "quest.xp"))?),
                (
                    "money_copper",
                    i64s(quests, |q| {
                        opt(q.money.map(wowbot_domain::Money::copper), "quest.money")
                    })?,
                ),
                (
                    "quest_type",
                    i32s(quests, |q| opt(q.quest_type, "quest.quest_type"))?,
                ),
                (
                    "zone_area",
                    i32s(quests, |q| {
                        opt(
                            q.zone_area.map(wowbot_domain::AreaId::get),
                            "quest.zone_area",
                        )
                    })?,
                ),
                ("repeatable", bools(quests, |q| q.repeatable)),
            ],
        ),
        item_stats(&d.items)?,
        item_effects(&d.items)?,
        child(
            "item_source",
            &["item_id", "kind", "source_id"],
            vec![
                (
                    "item_id",
                    i32s(src, |s| conv(s.item.get(), "item_source.item_id").map(Some))?,
                ),
                ("kind", texts(src, |s| Some(source_kind(s.from)))),
                (
                    "source_id",
                    i32s(src, |s| {
                        conv(s.from.entity_id(), "item_source.source_id").map(Some)
                    })?,
                ),
                (
                    "chance_tenths",
                    i16s(src, |s| opt(s.chance.map(|c| c.0), "item_source.chance"))?,
                ),
            ],
        ),
        child(
            "spawn",
            &["kind", "entity_id", "map_id", "n"],
            vec![
                ("kind", texts(sp, |s| Some(s.kind.as_str().to_owned()))),
                (
                    "entity_id",
                    i32s(sp, |s| conv(s.entity_id, "spawn.entity_id").map(Some))?,
                ),
                ("n", i32s(sp, |s| conv(s.n, "spawn.n").map(Some))?),
                (
                    "map_id",
                    i32s(sp, |s| conv(s.map.get(), "spawn.map_id").map(Some))?,
                ),
                ("x", f64s(sp, |s| Some(s.x))),
                ("y", f64s(sp, |s| Some(s.y))),
                ("z", f64s(sp, |s| s.z)),
                (
                    "ui_map_id",
                    i32s(sp, |s| {
                        opt(s.location.map(|l| l.ui_map.get()), "spawn.ui_map_id")
                    })?,
                ),
                ("map_x_pct", f64s(sp, |s| s.location.map(|l| l.x_pct))),
                ("map_y_pct", f64s(sp, |s| s.location.map(|l| l.y_pct))),
            ],
        ),
        party_cols("quest_start", &starts)?,
        party_cols("quest_end", &ends)?,
        child(
            "quest_objective",
            &["quest_id", "n"],
            vec![
                (
                    "quest_id",
                    i32s(objs, |o| {
                        conv(o.quest.get(), "quest_objective.quest_id").map(Some)
                    })?,
                ),
                (
                    "n",
                    i16s(objs, |o| conv(o.n, "quest_objective.n").map(Some))?,
                ),
                ("kind", texts(objs, |o| Some(o.kind.as_str().to_owned()))),
                (
                    "target",
                    i32s(objs, |o| opt(o.target, "quest_objective.target"))?,
                ),
                (
                    "count",
                    i32s(objs, |o| opt(o.count, "quest_objective.count"))?,
                ),
            ],
        ),
        child(
            "quest_prereq",
            &["quest_id", "pre_id"],
            vec![
                (
                    "quest_id",
                    i32s(pre, |p| {
                        conv(p.quest.get(), "quest_prereq.quest_id").map(Some)
                    })?,
                ),
                (
                    "pre_id",
                    i32s(pre, |p| conv(p.pre.get(), "quest_prereq.pre_id").map(Some))?,
                ),
                ("mode", texts(pre, |p| Some(p.mode.as_str().to_owned()))),
                ("breadcrumb", bools(pre, |p| p.breadcrumb)),
            ],
        ),
        child(
            "quest_reward",
            &["quest_id", "kind", "entity_id"],
            vec![
                (
                    "quest_id",
                    i32s(rew, |r| {
                        conv(r.quest.get(), "quest_reward.quest_id").map(Some)
                    })?,
                ),
                ("kind", texts(rew, |r| Some(r.kind.as_str().to_owned()))),
                (
                    "entity_id",
                    i32s(rew, |r| conv(r.id, "quest_reward.entity_id").map(Some))?,
                ),
                ("count", i32s(rew, |r| Ok(r.count))?),
            ],
        ),
        child(
            "quest_step",
            &["id"],
            vec![
                ("id", texts(steps, |s| Some(s.id.clone()))),
                (
                    "quest_id",
                    i32s(steps, |s| {
                        conv(s.quest.get(), "quest_step.quest_id").map(Some)
                    })?,
                ),
                ("n", i16s(steps, |s| conv(s.n, "quest_step.n").map(Some))?),
                ("action", texts(steps, |s| Some(s.action.clone()))),
                ("text", texts(steps, |s| s.text.clone())),
            ],
        ),
        child(
            "zone",
            &["ui_map_id"],
            vec![
                (
                    "ui_map_id",
                    i32s(&d.zones, |z| {
                        conv(z.ui_map.get(), "zone.ui_map_id").map(Some)
                    })?,
                ),
                (
                    "map_id",
                    i32s(&d.zones, |z| conv(z.map.get(), "zone.map_id").map(Some))?,
                ),
                ("name", texts(&d.zones, |z| Some(z.name.clone()))),
            ],
        ),
        child(
            "area",
            &["id"],
            vec![
                (
                    "id",
                    i32s(&d.areas, |a| conv(a.id.get(), "area.id").map(Some))?,
                ),
                ("name", texts(&d.areas, |a| Some(a.name.clone()))),
            ],
        ),
        child(
            "faction",
            &["id"],
            vec![
                (
                    "id",
                    i32s(&d.factions, |f| conv(f.id.get(), "faction.id").map(Some))?,
                ),
                ("name", texts(&d.factions, |f| Some(f.name.clone()))),
            ],
        ),
        child(
            "map",
            &["id"],
            vec![
                (
                    "id",
                    i32s(&d.maps, |m| conv(m.id.get(), "map.id").map(Some))?,
                ),
                ("name", texts(&d.maps, |m| Some(m.name.clone()))),
            ],
        ),
    ])
}
