//! Client table rows as wago.tools exports them, read by column name.

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use wowbot_domain::{
    AreaId, Bonding, FactionId, IconFileId, ItemId, MapId, Money, NamedArea, NamedFaction,
    NamedMap, Quality, QuestId, SpellId, UiMapId,
};
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::records::{
    ClientItemClass, ClientItemEffect, ClientItemRow, ClientSpell, ClientSpellEffect,
};

/// Parses a CSV by header names into `T`; any problem names the table.
fn rows<T: DeserializeOwned>(table: &str, bytes: &[u8]) -> Result<Vec<T>, SourceError> {
    let what = format!("{table}.csv");
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(bytes);
    reader
        .deserialize()
        .map(|r| {
            r.map_err(|e| SourceError::Parse {
                what: what.clone(),
                line: e.position().and_then(|p| usize::try_from(p.line()).ok()),
                message: e.to_string(),
            })
        })
        .collect()
}

const fn nonzero(v: u32) -> Option<u32> {
    if v == 0 { None } else { Some(v) }
}

fn named(name: String) -> Option<String> {
    (!name.trim().is_empty()).then_some(name)
}

#[derive(Deserialize)]
struct ItemSparseRow {
    #[serde(rename = "ID")]
    id: u32,
    #[serde(rename = "InventoryType")]
    inventory_type: u8,
    #[serde(rename = "ItemLevel")]
    item_level: u16,
    #[serde(rename = "RequiredLevel")]
    required_level: u8,
    #[serde(rename = "OverallQualityID")]
    quality: u8,
    #[serde(rename = "Bonding")]
    bonding: u8,
    #[serde(rename = "SellPrice")]
    sell_price: u64,
    #[serde(rename = "Description_lang")]
    description: String,
    #[serde(rename = "StartQuestID")]
    start_quest: u32,
}

/// `ItemSparse`. Unknown quality or bonding values become `None`.
pub fn item_sparse(bytes: &[u8]) -> Result<Vec<ClientItemRow>, SourceError> {
    Ok(rows::<ItemSparseRow>("ItemSparse", bytes)?
        .into_iter()
        .map(|r| ClientItemRow {
            id: ItemId::new(r.id),
            inventory_type: r.inventory_type,
            item_level: r.item_level,
            required_level: r.required_level,
            quality: Quality::try_from(r.quality).ok(),
            bonding: Bonding::try_from(r.bonding).ok(),
            sell_price: Money(r.sell_price),
            flavour: named(r.description),
            starts_quest: nonzero(r.start_quest).map(QuestId::new),
        })
        .collect())
}

#[derive(Deserialize)]
struct ItemRow {
    #[serde(rename = "ID")]
    id: u32,
    #[serde(rename = "ClassID")]
    class_id: u8,
    #[serde(rename = "SubclassID")]
    subclass_id: u8,
    #[serde(rename = "IconFileDataID")]
    icon: u32,
}

/// `Item`.
pub fn items(bytes: &[u8]) -> Result<Vec<ClientItemClass>, SourceError> {
    Ok(rows::<ItemRow>("Item", bytes)?
        .into_iter()
        .map(|r| ClientItemClass {
            id: ItemId::new(r.id),
            class_id: r.class_id,
            subclass_id: r.subclass_id,
            icon_file: nonzero(r.icon).map(IconFileId::new),
        })
        .collect())
}

#[derive(Deserialize)]
pub struct EffectRow {
    #[serde(rename = "ID")]
    id: u32,
    #[serde(rename = "TriggerType")]
    trigger_type: u8,
    #[serde(rename = "SpellID")]
    spell: u32,
}

/// Forever `ItemEffect` (linked to items through `ItemXItemEffect`).
pub fn item_effects(bytes: &[u8]) -> Result<Vec<EffectRow>, SourceError> {
    rows("ItemEffect", bytes)
}

#[derive(Deserialize)]
pub struct LinkRow {
    #[serde(rename = "ItemEffectID")]
    effect: u32,
    #[serde(rename = "ItemID")]
    item: u32,
}

/// `ItemXItemEffect`.
pub fn item_x_effects(bytes: &[u8]) -> Result<Vec<LinkRow>, SourceError> {
    rows("ItemXItemEffect", bytes)
}

/// Joins links to effects, in link order; links to unknown effects are dropped.
pub fn join_effects(links: &[LinkRow], effects: &[EffectRow]) -> Vec<ClientItemEffect> {
    let by_id: HashMap<u32, &EffectRow> = effects.iter().map(|e| (e.id, e)).collect();
    links
        .iter()
        .filter_map(|l| {
            let e = by_id.get(&l.effect)?;
            Some(ClientItemEffect {
                item: ItemId::new(l.item),
                trigger_type: e.trigger_type,
                spell: SpellId::new(e.spell),
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct EraEffectRow {
    #[serde(rename = "ParentItemID")]
    item: u32,
    #[serde(rename = "TriggerType")]
    trigger_type: u8,
    #[serde(rename = "SpellID")]
    spell: u32,
}

/// Era `ItemEffect`, which names its item directly.
pub fn era_item_effects(bytes: &[u8]) -> Result<Vec<ClientItemEffect>, SourceError> {
    Ok(rows::<EraEffectRow>("ItemEffect", bytes)?
        .into_iter()
        .map(|r| ClientItemEffect {
            item: ItemId::new(r.item),
            trigger_type: r.trigger_type,
            spell: SpellId::new(r.spell),
        })
        .collect())
}

#[derive(Deserialize)]
struct NameRow {
    #[serde(rename = "ID")]
    id: u32,
    #[serde(rename = "Name_lang")]
    name: String,
}

fn names(table: &str, bytes: &[u8]) -> Result<Vec<(u32, String)>, SourceError> {
    Ok(rows::<NameRow>(table, bytes)?
        .into_iter()
        .filter_map(|r| Some((r.id, named(r.name)?)))
        .collect())
}

/// `SpellName`.
pub fn spell_names(bytes: &[u8]) -> Result<Vec<(SpellId, String)>, SourceError> {
    Ok(names("SpellName", bytes)?
        .into_iter()
        .map(|(id, n)| (SpellId::new(id), n))
        .collect())
}

#[derive(Deserialize)]
struct SpellRow {
    #[serde(rename = "ID")]
    id: u32,
    #[serde(rename = "Description_lang")]
    description: String,
}

#[derive(Deserialize)]
struct SpellEffectRow {
    #[serde(rename = "SpellID")]
    spell: u32,
    #[serde(rename = "DifficultyID")]
    difficulty: u32,
    #[serde(rename = "EffectIndex")]
    index: u8,
    #[serde(rename = "EffectBasePointsF")]
    base_points: f64,
    /// Forever only: the amount spreads this fraction around the base (0.2 = ±10%).
    #[serde(rename = "Variance", default)]
    variance: f64,
    /// Era only: integer base points, one below the value when `EffectDieSides` is 1.
    #[serde(rename = "EffectBasePoints", default)]
    base_int: Option<i32>,
    /// Era only.
    #[serde(rename = "EffectDieSides", default)]
    die_sides: Option<i32>,
    #[serde(rename = "EffectAuraPeriod")]
    period_ms: u32,
    #[serde(rename = "EffectChainTargets")]
    chain_targets: u32,
}

#[derive(Deserialize)]
struct SpellMiscRow {
    #[serde(rename = "SpellID")]
    spell: u32,
    #[serde(rename = "DifficultyID")]
    difficulty: u32,
    #[serde(rename = "DurationIndex")]
    duration: u32,
}

#[derive(Deserialize)]
struct SpellDurationRow {
    #[serde(rename = "ID")]
    id: u32,
    #[serde(rename = "Duration")]
    duration_ms: i64,
}

/// Base points in hundredths; `None` when out of `i32` range or not finite.
fn hundredths(points: f64) -> Option<i32> {
    let h = (points * 100.0).round();
    #[allow(
        clippy::cast_possible_truncation,
        reason = "range and finiteness are checked first"
    )]
    (h.is_finite() && h.abs() <= f64::from(i32::MAX)).then_some(h as i32)
}

fn entry(by_id: &mut BTreeMap<u32, ClientSpell>, id: u32) -> &mut ClientSpell {
    by_id.entry(id).or_insert_with(|| ClientSpell {
        id: SpellId::new(id),
        description: String::new(),
        duration_ms: None,
        effects: vec![],
    })
}

/// The effect's amount as (min, max) hundredths. Forever fills `EffectBasePointsF`,
/// spread by `Variance` into a whole-point range; Era leaves it 0 and rolls
/// `EffectBasePoints + 1d(EffectDieSides)`.
fn amount(r: &SpellEffectRow) -> Option<(i32, i32)> {
    if let (Some(base), true) = (r.base_int, r.base_points == 0.0) {
        let dice = r.die_sides.unwrap_or(0).max(0);
        let lo = base.checked_add(dice.min(1))?.checked_mul(100)?;
        let hi = base.checked_add(dice)?.checked_mul(100)?;
        return Some((lo, hi));
    }
    if r.variance > 0.0 && r.variance.is_finite() {
        let half = r.variance / 2.0;
        let lo = hundredths((r.base_points * (1.0 - half)).round())?;
        let hi = hundredths((r.base_points * (1.0 + half)).round())?;
        return Some((lo.min(hi), lo.max(hi)));
    }
    let h = hundredths(r.base_points)?;
    Some((h, h))
}

/// The CSVs of `Spell`, `SpellEffect`, `SpellMisc` and `SpellDuration`.
pub struct SpellTables<'a> {
    /// `Spell`.
    pub spell: &'a [u8],
    /// `SpellEffect`.
    pub effect: &'a [u8],
    /// `SpellMisc`.
    pub misc: &'a [u8],
    /// `SpellDuration`.
    pub duration: &'a [u8],
}

/// Spell descriptions joined with their effects and durations, by spell id.
/// Only difficulty 0 counts; a negative (unlimited) or zero duration is `None`.
pub fn spells(t: &SpellTables<'_>) -> Result<Vec<ClientSpell>, SourceError> {
    let durations: HashMap<u32, u32> = rows::<SpellDurationRow>("SpellDuration", t.duration)?
        .into_iter()
        .filter_map(|r| Some((r.id, u32::try_from(r.duration_ms).ok().and_then(nonzero)?)))
        .collect();
    let mut by_id: BTreeMap<u32, ClientSpell> = BTreeMap::new();
    for r in rows::<SpellRow>("Spell", t.spell)? {
        entry(&mut by_id, r.id).description = r.description;
    }
    for r in rows::<SpellMiscRow>("SpellMisc", t.misc)? {
        if r.difficulty == 0 {
            entry(&mut by_id, r.spell).duration_ms = durations.get(&r.duration).copied();
        }
    }
    for r in rows::<SpellEffectRow>("SpellEffect", t.effect)? {
        if r.difficulty != 0 {
            continue;
        }
        if let Some((min_hundredths, max_hundredths)) = amount(&r) {
            entry(&mut by_id, r.spell).effects.push(ClientSpellEffect {
                index: r.index,
                min_hundredths,
                max_hundredths,
                period_ms: r.period_ms,
                chain_targets: r.chain_targets,
            });
        }
    }
    let mut spells: Vec<ClientSpell> = by_id.into_values().collect();
    for s in &mut spells {
        s.effects.sort_by_key(|e| e.index);
    }
    Ok(spells)
}

/// `UiMap`.
pub fn ui_maps(bytes: &[u8]) -> Result<Vec<(UiMapId, String)>, SourceError> {
    Ok(names("UiMap", bytes)?
        .into_iter()
        .map(|(id, n)| (UiMapId::new(id), n))
        .collect())
}

/// `Faction`.
pub fn factions(bytes: &[u8]) -> Result<Vec<NamedFaction>, SourceError> {
    Ok(names("Faction", bytes)?
        .into_iter()
        .map(|(id, name)| NamedFaction {
            id: FactionId::new(id),
            name,
        })
        .collect())
}

#[derive(Deserialize)]
struct MapRow {
    #[serde(rename = "ID")]
    id: u32,
    #[serde(rename = "MapName_lang")]
    name: String,
}

/// `Map`.
pub fn maps(bytes: &[u8]) -> Result<Vec<NamedMap>, SourceError> {
    Ok(rows::<MapRow>("Map", bytes)?
        .into_iter()
        .filter_map(|r| {
            Some(NamedMap {
                id: MapId::new(r.id),
                name: named(r.name)?,
            })
        })
        .collect())
}

#[derive(Deserialize)]
struct AreaRow {
    #[serde(rename = "ID")]
    id: u32,
    #[serde(rename = "AreaName_lang")]
    name: String,
}

/// `AreaTable`.
pub fn areas(bytes: &[u8]) -> Result<Vec<NamedArea>, SourceError> {
    Ok(rows::<AreaRow>("AreaTable", bytes)?
        .into_iter()
        .filter_map(|r| {
            Some(NamedArea {
                id: AreaId::new(r.id),
                name: named(r.name)?,
            })
        })
        .collect())
}

#[derive(Deserialize)]
struct ManifestRow {
    #[serde(rename = "ID")]
    id: u32,
    #[serde(rename = "FilePath")]
    path: String,
    #[serde(rename = "FileName")]
    file: String,
}

/// `ManifestInterfaceData`, keeping only files under `Interface\ICONS\`.
pub fn icon_files(bytes: &[u8]) -> Result<Vec<(IconFileId, String)>, SourceError> {
    Ok(rows::<ManifestRow>("ManifestInterfaceData", bytes)?
        .into_iter()
        .filter(|r| r.path.eq_ignore_ascii_case("Interface\\ICONS\\"))
        .map(|r| (IconFileId::new(r.id), r.file))
        .collect())
}

#[cfg(test)]
mod spell_tests {
    use super::*;

    fn row(base_points: f64, base_int: Option<i32>, die_sides: Option<i32>) -> SpellEffectRow {
        SpellEffectRow {
            spell: 1,
            difficulty: 0,
            index: 0,
            base_points,
            variance: 0.0,
            base_int,
            die_sides,
            period_ms: 0,
            chain_targets: 0,
        }
    }

    #[test]
    fn amounts_from_forever_and_era_columns() {
        assert_eq!(amount(&row(2.5, None, None)), Some((250, 250)));
        assert_eq!(
            amount(&row(0.0, Some(199), Some(1))),
            Some((20_000, 20_000))
        );
        assert_eq!(amount(&row(0.0, Some(5), Some(0))), Some((500, 500)));
        assert_eq!(
            amount(&row(0.0, Some(4), Some(6))),
            Some((500, 1_000)),
            "era dice"
        );
        assert_eq!(amount(&row(f64::NAN, None, None)), None);
    }

    #[test]
    fn forever_variance_is_a_whole_point_range() {
        // Sulfuras's Fireball and Lightning Bolt (Rank 1), as Wowhead shows them.
        let fireball = SpellEffectRow {
            variance: 0.200_000_002_98,
            ..row(303.0, None, None)
        };
        assert_eq!(amount(&fireball), Some((27_300, 33_300)));
        let bolt = SpellEffectRow {
            variance: 0.142_857_149_24,
            ..row(16.0, None, None)
        };
        assert_eq!(amount(&bolt), Some((1_500, 1_700)));
    }
}
