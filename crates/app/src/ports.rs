//! Driven ports.

use std::future::Future;

use wowbot_domain::{
    DataVersion, ItemId, ItemView, NpcId, NpcView, ObjectId, ObjectView, QuestId, QuestView,
    Relation, RelationPage,
};

/// The catalog could not answer.
#[derive(Debug, thiserror::Error)]
#[error("catalog unavailable: {0}")]
pub struct CatalogError(#[source] pub Box<dyn std::error::Error + Send + Sync>);

/// Read access to the catalog.
pub trait Catalog: Send + Sync {
    /// An item's view; `None` when unknown.
    fn item_view(
        &self,
        id: ItemId,
    ) -> impl Future<Output = Result<Option<ItemView>, CatalogError>> + Send;
    /// A quest's view; `None` when unknown.
    fn quest_view(
        &self,
        id: QuestId,
    ) -> impl Future<Output = Result<Option<QuestView>, CatalogError>> + Send;
    /// An NPC's view; `None` when unknown.
    fn npc_view(
        &self,
        id: NpcId,
    ) -> impl Future<Output = Result<Option<NpcView>, CatalogError>> + Send;
    /// An object's view; `None` when unknown.
    fn object_view(
        &self,
        id: ObjectId,
    ) -> impl Future<Output = Result<Option<ObjectView>, CatalogError>> + Send;
    /// One page of a relation; `None` when the parent entity does not exist.
    fn relation_page(
        &self,
        rel: Relation,
        page: u16,
    ) -> impl Future<Output = Result<Option<RelationPage>, CatalogError>> + Send;
    /// The data behind the catalog; `None` before the first applied ingest run.
    fn data_version(
        &self,
    ) -> impl Future<Output = Result<Option<DataVersion>, CatalogError>> + Send;
}
