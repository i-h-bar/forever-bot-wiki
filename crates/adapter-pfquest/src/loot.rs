//! pfQuest's item and reference-loot tables, turned into drop sources.
//!
//! `items[item]["U"][npc] = chance` and `["O"][object] = chance` are direct drops;
//! `["R"][ref] = chance` is the chance within a shared loot table, which
//! `refloot[ref]["U"]`/`["O"]` lists the NPCs and objects of. `["V"]` (vendors)
//! is not a drop and is skipped. A chance of 0 means "unknown".

use std::collections::BTreeMap;

use wowbot_domain::{ChanceTenths, ItemId, ItemSource, NpcId, ObjectId, SourceRef};

use crate::lua::{Key, Value};

/// Shared loot tables listing more NPCs and objects than this are world-drop
/// pools (one random green across hundreds of mobs) and are not followed;
/// boss and dungeon pools are far smaller.
pub const MAX_POOL_SOURCES: usize = 25;

/// Every NPC and object drop in `items`, resolving `refloot` references.
/// One row per (item, source); the highest chance wins.
///
/// # Errors
/// A message when either file's top level is not a table.
pub fn drops(items: &Value, refloot: &Value) -> Result<Vec<ItemSource>, String> {
    let items = fields(items).ok_or("items: top level is not a table")?;
    let refs: BTreeMap<u32, &Value> = fields(refloot)
        .ok_or("refloot: top level is not a table")?
        .iter()
        .filter_map(|(k, v)| Some((int(k)?, v)))
        .collect();
    let mut best: BTreeMap<(ItemId, SourceRef), Option<ChanceTenths>> = BTreeMap::new();
    let mut add = |item: ItemId, from: SourceRef, chance: Option<ChanceTenths>| {
        let slot = best.entry((item, from)).or_insert(chance);
        *slot = (*slot).max(chance);
    };
    for (key, entry) in items {
        let Some(item) = int(key).map(ItemId::new) else {
            continue;
        };
        for (from, chance) in direct(entry) {
            add(item, from, chance);
        }
        for (r, chance) in numbers(entry, "R") {
            let Some(table) = refs.get(&r) else { continue };
            if direct(table).count() > MAX_POOL_SOURCES {
                continue;
            }
            for (from, _) in direct(table) {
                add(item, from, chance);
            }
        }
    }
    Ok(best
        .into_iter()
        .map(|((item, from), chance)| ItemSource { item, from, chance })
        .collect())
}

fn fields(v: &Value) -> Option<&[(Key, Value)]> {
    match v {
        Value::Table(f) => Some(f),
        Value::Num(_) => None,
    }
}

const fn int(k: &Key) -> Option<u32> {
    match k {
        Key::Int(n) => Some(*n),
        Key::Str(_) => None,
    }
}

/// `entry[name]` as (id, chance) pairs; 0 or out-of-range chances are `None`.
fn numbers<'a>(
    entry: &'a Value,
    name: &'a str,
) -> impl Iterator<Item = (u32, Option<ChanceTenths>)> + 'a {
    fields(entry)
        .unwrap_or_default()
        .iter()
        .filter(move |(k, _)| matches!(k, Key::Str(s) if s == name))
        .filter_map(|(_, v)| fields(v))
        .flatten()
        .filter_map(|(k, v)| {
            let chance = match v {
                Value::Num(p) if *p > 0.0 => ChanceTenths::from_percent(*p),
                _ => None,
            };
            Some((int(k)?, chance))
        })
}

/// `entry["U"]` NPCs and `entry["O"]` objects.
fn direct(entry: &Value) -> impl Iterator<Item = (SourceRef, Option<ChanceTenths>)> + '_ {
    let npcs = numbers(entry, "U").map(|(id, c)| (SourceRef::Npc(NpcId::new(id)), c));
    let objects = numbers(entry, "O").map(|(id, c)| (SourceRef::Object(ObjectId::new(id)), c));
    npcs.chain(objects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lua::parse_assignment;

    fn src(item: u32, from: SourceRef, pct: Option<f64>) -> ItemSource {
        ItemSource {
            item: ItemId::new(item),
            from,
            chance: pct.and_then(ChanceTenths::from_percent),
        }
    }

    fn npc(id: u32) -> SourceRef {
        SourceRef::Npc(NpcId::new(id))
    }

    #[test]
    fn direct_and_reference_drops_for_vancleef() {
        let items = parse_assignment(
            r#"pfDB["items"]["data"] = {
  [17] = {},
  [2874] = { ["U"] = { [639] = 100, }, },
  [5191] = { ["R"] = { [30065] = 20, }, },
  [5192] = { ["R"] = { [30070] = 40, [99999] = 5, }, },
  [2589] = { ["U"] = { [639] = 13, [6] = 0, }, ["O"] = { [2843] = 2.5, }, ["V"] = { [3160] = 0, }, },
}"#,
        )
        .unwrap();
        let refloot = parse_assignment(
            r#"pfDB["refloot"]["data"] = {
  [30065] = { ["U"] = { [639] = 1, }, ["O"] = { [7] = 1, }, },
  [30070] = { ["U"] = { [646] = 1, }, },
}"#,
        )
        .unwrap();
        assert_eq!(
            drops(&items, &refloot).unwrap(),
            vec![
                src(2589, npc(6), None),
                src(2589, npc(639), Some(13.0)),
                src(2589, SourceRef::Object(ObjectId::new(2843)), Some(2.5)),
                src(2874, npc(639), Some(100.0)),
                src(5191, npc(639), Some(20.0)),
                src(5191, SourceRef::Object(ObjectId::new(7)), Some(20.0)),
                src(5192, npc(646), Some(40.0)),
            ]
        );
    }

    #[test]
    fn a_source_reached_twice_keeps_the_higher_chance() {
        let items = parse_assignment(
            "x = { [1] = { [\"U\"] = { [5] = 10, }, [\"R\"] = { [9] = 30, }, }, }",
        )
        .unwrap();
        let refloot = parse_assignment("x = { [9] = { [\"U\"] = { [5] = 1, }, }, }").unwrap();
        assert_eq!(
            drops(&items, &refloot).unwrap(),
            vec![src(1, npc(5), Some(30.0))]
        );
    }

    #[test]
    fn world_drop_pools_are_not_followed() {
        let items =
            parse_assignment("x = { [1] = { [\"R\"] = { [8] = 0.5, [9] = 20, }, }, }").unwrap();
        let entries = |ids: std::ops::RangeInclusive<usize>| {
            ids.map(|id| format!("[{id}] = 1, "))
                .collect::<Vec<_>>()
                .concat()
        };
        let world = entries(1001..=1001 + MAX_POOL_SOURCES);
        let pool = entries(1..=MAX_POOL_SOURCES);
        let refloot = parse_assignment(&format!(
            "x = {{ [8] = {{ [\"U\"] = {{ {world} }}, }}, [9] = {{ [\"U\"] = {{ {pool} }}, }}, }}"
        ))
        .unwrap();
        let got = drops(&items, &refloot).unwrap();
        assert_eq!(got.len(), MAX_POOL_SOURCES);
        assert!(got.iter().all(|s| s.from.entity_id() <= 1000), "{got:?}");
    }

    #[test]
    fn non_table_top_level_is_an_error() {
        let num = Value::Num(1.0);
        assert!(drops(&num, &Value::Table(vec![])).is_err());
        assert!(drops(&Value::Table(vec![]), &num).is_err());
    }
}
