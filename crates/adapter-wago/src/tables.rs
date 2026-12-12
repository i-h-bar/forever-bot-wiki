//! Client table rows as wago.tools exports them, read by column name.

use std::collections::HashMap;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use wowbot_domain::{
    AreaId, Bonding, FactionId, IconFileId, ItemId, MapId, Money, NamedArea, NamedFaction,
    NamedMap, Quality, QuestId, SpellId, UiMapId,
};
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::records::{ClientItemClass, ClientItemEffect, ClientItemRow};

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
