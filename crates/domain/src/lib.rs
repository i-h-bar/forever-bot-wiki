//! Pure domain types for the WoW Forever link bot: identifiers, game entities
//! and the catalog the ingest produces. No I/O lives here.

pub mod brackets;
pub mod build;
pub mod fuzzy;
pub mod ids;
pub mod money;
pub mod versions;

pub use brackets::BracketNameExtractor;
pub use build::{ClientBuild, ParseBuildError};
pub use ids::{
    AreaId, FactionId, IconFileId, ItemId, MapId, NpcId, ObjectId, QuestId, SpellId, UiMapId,
};
pub use money::Money;
pub use versions::{ForeverDbVersion, ItemDbCommit, SourceVersions};
pub mod catalog;
pub mod difficulty;
pub mod item;
pub mod lookup;
pub mod names;
pub mod npc;
pub mod object;
pub mod quest;
pub mod source;
pub mod text;
pub mod view;
pub mod world;
pub mod wowhead;

pub use catalog::{CatalogData, RowCounts};
pub use difficulty::*;
pub use fuzzy::{MAX_MATCHES, Matches, NameIndex, prepare};
pub use item::*;
pub use lookup::*;
pub use names::*;
pub use npc::*;
pub use object::*;
pub use quest::*;
pub use source::*;
pub use view::*;
pub use world::*;
pub use wowhead::*;
