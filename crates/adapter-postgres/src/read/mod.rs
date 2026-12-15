//! The bot's read-only view of the catalog.

mod names;
mod relations;
mod views;

use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use wowbot_app::{Catalog, CatalogError, Names};
use wowbot_domain::{
    Candidate, DataVersion, EntityRef, ItemId, ItemView, NpcId, NpcView, ObjectId, ObjectView,
    QuestId, QuestView, Relation, RelationPage,
};

fn cat_err(e: sqlx::Error) -> CatalogError {
    CatalogError(Box::new(e))
}

/// Reads the catalog as the bot's read-only role.
#[derive(Debug, Clone)]
pub struct PgReader {
    pool: PgPool,
}

impl PgReader {
    /// Connects to `url`.
    ///
    /// # Errors
    /// [`CatalogError`] if the database cannot be reached.
    pub async fn connect(url: &str) -> Result<Self, CatalogError> {
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(Duration::from_secs(2))
            .connect(url)
            .await
            .map_err(cat_err)?;
        Ok(Self { pool })
    }
}

impl Catalog for PgReader {
    async fn item_view(&self, id: ItemId) -> Result<Option<ItemView>, CatalogError> {
        views::item_view(&self.pool, id).await
    }

    async fn quest_view(&self, id: QuestId) -> Result<Option<QuestView>, CatalogError> {
        views::quest_view(&self.pool, id).await
    }

    async fn npc_view(&self, id: NpcId) -> Result<Option<NpcView>, CatalogError> {
        views::npc_view(&self.pool, id).await
    }

    async fn object_view(&self, id: ObjectId) -> Result<Option<ObjectView>, CatalogError> {
        views::object_view(&self.pool, id).await
    }

    async fn relation_page(
        &self,
        rel: Relation,
        page: u16,
    ) -> Result<Option<RelationPage>, CatalogError> {
        relations::relation_page(&self.pool, rel, page).await
    }

    async fn data_version(&self) -> Result<Option<DataVersion>, CatalogError> {
        let row: Option<(Option<String>, Option<String>)> =
            sqlx::query_as("SELECT forever_db_version, wowf_build FROM catalog.data_version")
                .fetch_optional(&self.pool)
                .await
                .map_err(cat_err)?;
        Ok(row.and_then(|(fdb, build)| {
            Some(DataVersion {
                forever_db: fdb?,
                client_build: build?,
            })
        }))
    }
}

impl Names for PgReader {
    async fn names(&self) -> Result<Vec<(EntityRef, String)>, CatalogError> {
        names::names(&self.pool).await
    }

    async fn candidates(&self, entities: &[EntityRef]) -> Result<Vec<Candidate>, CatalogError> {
        names::candidates(&self.pool, entities).await
    }
}
