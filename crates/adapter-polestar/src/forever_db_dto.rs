//! forever-db table rows exactly as the published schema describes them
//! (schema version 1), and their conversion to domain types.

use serde::Deserialize;
use wowbot_domain::{
    AreaId, ChanceTenths, GameObject, ItemId, ItemSource, MapFrame, MapId, Money, Npc, NpcId,
    NpcRank, ObjectId, ObjectiveKind, PrereqMode, Quest, QuestEnd, QuestId, QuestObjective,
    QuestParty, QuestPrereq, QuestReward, QuestStart, QuestStep, RewardKind, Side, SourceRef,
    Spawn, SpawnKind, UiMapId,
};
use wowbot_ingest_core::records::FdbItem;

/// A row that converts to a domain value, or explains why not.
pub trait Row: for<'de> Deserialize<'de> {
    type Out;
    fn convert(self) -> Result<Self::Out, String>;
}

#[derive(Deserialize)]
pub struct Index {
    pub version: String,
    #[serde(rename = "clientBuild")]
    pub client_build: String,
    #[serde(rename = "schemaVersion")]
    pub schema_version: u32,
}

#[derive(Deserialize)]
pub struct ItemRow {
    id: u32,
    name: Option<String>,
    quest_item: Option<bool>,
}

impl Row for ItemRow {
    type Out = FdbItem;
    fn convert(self) -> Result<FdbItem, String> {
        Ok(FdbItem {
            id: ItemId::new(self.id),
            name: self.name,
            quest_item: self.quest_item.unwrap_or(false),
        })
    }
}

#[derive(Deserialize)]
pub struct NpcRow {
    id: u32,
    name: Option<String>,
    subname: Option<String>,
    level_min: Option<u16>,
    level_max: Option<u16>,
    faction_template: Option<u32>,
    rank: Option<u8>,
}

impl Row for NpcRow {
    type Out = Npc;
    fn convert(self) -> Result<Npc, String> {
        let rank = self
            .rank
            .map(|r| NpcRank::try_from(r).map_err(|r| format!("unknown npc rank {r}")))
            .transpose()?;
        Ok(Npc {
            id: NpcId::new(self.id),
            name: self.name,
            subname: self.subname,
            level_min: self.level_min,
            level_max: self.level_max,
            rank,
            faction_template: self.faction_template,
        })
    }
}

#[derive(Deserialize)]
pub struct ObjectRow {
    id: u32,
    name: Option<String>,
    #[serde(rename = "type")]
    object_type: Option<u32>,
}

impl Row for ObjectRow {
    type Out = GameObject;
    fn convert(self) -> Result<GameObject, String> {
        Ok(GameObject {
            id: ObjectId::new(self.id),
            name: self.name,
            object_type: self.object_type,
        })
    }
}

#[derive(Deserialize)]
pub struct QuestRow {
    id: u32,
    title: Option<String>,
    level: Option<u16>,
    min_level: Option<u16>,
    races: Option<u64>,
    classes: Option<u32>,
    side: Option<u8>,
    xp: Option<u32>,
    money_copper: Option<u64>,
    #[serde(rename = "type")]
    quest_type: Option<u32>,
    zone_area: Option<u32>,
    repeatable: Option<bool>,
}

impl Row for QuestRow {
    type Out = Quest;
    fn convert(self) -> Result<Quest, String> {
        let side =
            Side::try_from(self.side.unwrap_or(0)).map_err(|s| format!("unknown side {s}"))?;
        Ok(Quest {
            id: QuestId::new(self.id),
            title: self.title,
            level: self.level,
            min_level: self.min_level,
            races: self.races.unwrap_or(0),
            classes: self.classes.unwrap_or(0),
            side,
            xp: self.xp,
            money: self.money_copper.map(Money),
            quest_type: self.quest_type,
            zone_area: self.zone_area.map(AreaId::new),
            repeatable: self.repeatable.unwrap_or(false),
        })
    }
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum PartyKind {
    Npc,
    Object,
    Item,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum EndKind {
    Npc,
    Object,
}

const fn party(kind: PartyKind, id: u32) -> QuestParty {
    match kind {
        PartyKind::Npc => QuestParty::Npc(NpcId::new(id)),
        PartyKind::Object => QuestParty::Object(ObjectId::new(id)),
        PartyKind::Item => QuestParty::Item(ItemId::new(id)),
    }
}

#[derive(Deserialize)]
pub struct QuestStartRow {
    quest: u32,
    kind: PartyKind,
    id: u32,
}

impl Row for QuestStartRow {
    type Out = QuestStart;
    fn convert(self) -> Result<QuestStart, String> {
        Ok(QuestStart {
            quest: QuestId::new(self.quest),
            by: party(self.kind, self.id),
        })
    }
}

#[derive(Deserialize)]
pub struct QuestEndRow {
    quest: u32,
    kind: EndKind,
    id: u32,
}

impl Row for QuestEndRow {
    type Out = QuestEnd;
    fn convert(self) -> Result<QuestEnd, String> {
        let kind = match self.kind {
            EndKind::Npc => PartyKind::Npc,
            EndKind::Object => PartyKind::Object,
        };
        Ok(QuestEnd {
            quest: QuestId::new(self.quest),
            by: party(kind, self.id),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ObjectiveKindDto {
    Kill,
    Item,
    Object,
    Event,
    Talk,
}

#[derive(Deserialize)]
pub struct QuestObjectiveRow {
    quest: u32,
    n: u16,
    kind: ObjectiveKindDto,
    target: Option<u32>,
    count: Option<u32>,
}

impl Row for QuestObjectiveRow {
    type Out = QuestObjective;
    fn convert(self) -> Result<QuestObjective, String> {
        let kind = match self.kind {
            ObjectiveKindDto::Kill => ObjectiveKind::Kill,
            ObjectiveKindDto::Item => ObjectiveKind::Item,
            ObjectiveKindDto::Object => ObjectiveKind::Object,
            ObjectiveKindDto::Event => ObjectiveKind::Event,
            ObjectiveKindDto::Talk => ObjectiveKind::Talk,
        };
        Ok(QuestObjective {
            quest: QuestId::new(self.quest),
            n: self.n,
            kind,
            target: self.target,
            count: self.count,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ModeDto {
    All,
    Any,
}

#[derive(Deserialize)]
pub struct QuestPrereqRow {
    quest: u32,
    pre: u32,
    mode: ModeDto,
    breadcrumb: Option<bool>,
}

impl Row for QuestPrereqRow {
    type Out = QuestPrereq;
    fn convert(self) -> Result<QuestPrereq, String> {
        let mode = match self.mode {
            ModeDto::All => PrereqMode::All,
            ModeDto::Any => PrereqMode::Any,
        };
        Ok(QuestPrereq {
            quest: QuestId::new(self.quest),
            pre: QuestId::new(self.pre),
            mode,
            breadcrumb: self.breadcrumb.unwrap_or(false),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum RewardKindDto {
    Item,
    Choice,
    Rep,
}

#[derive(Deserialize)]
pub struct QuestRewardRow {
    quest: u32,
    kind: RewardKindDto,
    id: u32,
    count: Option<i32>,
}

impl Row for QuestRewardRow {
    type Out = QuestReward;
    fn convert(self) -> Result<QuestReward, String> {
        let kind = match self.kind {
            RewardKindDto::Item => RewardKind::Item,
            RewardKindDto::Choice => RewardKind::Choice,
            RewardKindDto::Rep => RewardKind::Rep,
        };
        Ok(QuestReward {
            quest: QuestId::new(self.quest),
            kind,
            id: self.id,
            count: self.count,
        })
    }
}

#[derive(Deserialize)]
pub struct StepRow {
    quest: u32,
    n: u16,
    id: String,
    action: String,
    text: Option<String>,
}

impl Row for StepRow {
    type Out = QuestStep;
    fn convert(self) -> Result<QuestStep, String> {
        Ok(QuestStep {
            id: self.id,
            quest: QuestId::new(self.quest),
            n: self.n,
            action: self.action,
            text: self.text,
        })
    }
}

#[derive(Deserialize)]
pub struct ItemSourceRow {
    item: u32,
    kind: PartyKind,
    id: u32,
    chance: Option<f64>,
}

impl Row for ItemSourceRow {
    type Out = ItemSource;
    fn convert(self) -> Result<ItemSource, String> {
        let from = match self.kind {
            PartyKind::Npc => SourceRef::Npc(NpcId::new(self.id)),
            PartyKind::Object => SourceRef::Object(ObjectId::new(self.id)),
            PartyKind::Item => SourceRef::Item(ItemId::new(self.id)),
        };
        let chance = self
            .chance
            .map(|c| {
                ChanceTenths::from_percent(c)
                    .ok_or_else(|| format!("chance {c} is not a percentage"))
            })
            .transpose()?;
        Ok(ItemSource {
            item: ItemId::new(self.item),
            from,
            chance,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum SpawnKindDto {
    Npc,
    Object,
}

#[derive(Deserialize)]
pub struct SpawnRow {
    kind: SpawnKindDto,
    id: u32,
    map: u32,
    n: u32,
    x: f64,
    y: f64,
    z: Option<f64>,
}

impl Row for SpawnRow {
    type Out = Spawn;
    fn convert(self) -> Result<Spawn, String> {
        let kind = match self.kind {
            SpawnKindDto::Npc => SpawnKind::Npc,
            SpawnKindDto::Object => SpawnKind::Object,
        };
        Ok(Spawn {
            kind,
            entity_id: self.id,
            n: self.n,
            map: MapId::new(self.map),
            x: self.x,
            y: self.y,
            z: self.z,
            location: None,
        })
    }
}

#[derive(Deserialize)]
pub struct UiMapRow {
    ui_map: u32,
    map: u32,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

impl Row for UiMapRow {
    type Out = MapFrame;
    fn convert(self) -> Result<MapFrame, String> {
        Ok(MapFrame {
            ui_map: UiMapId::new(self.ui_map),
            map: MapId::new(self.map),
            left: self.left,
            right: self.right,
            top: self.top,
            bottom: self.bottom,
        })
    }
}
