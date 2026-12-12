//! Connecting and migrating.

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use wowbot_ingest_core::error::WriteError;

/// The catalog database.
#[derive(Debug, Clone)]
pub struct PgCatalog {
    pub(crate) pool: PgPool,
}

pub fn db_err(e: impl std::fmt::Display) -> WriteError {
    WriteError(e.to_string())
}

impl PgCatalog {
    /// Connects to `url`.
    ///
    /// # Errors
    /// [`WriteError`] if the database cannot be reached.
    pub async fn connect(url: &str) -> Result<Self, WriteError> {
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect(url)
            .await
            .map_err(db_err)?;
        Ok(Self { pool })
    }

    /// Applies pending migrations.
    ///
    /// # Errors
    /// [`WriteError`] if a migration fails.
    pub async fn migrate(&self) -> Result<(), WriteError> {
        sqlx::migrate!("./migrations")
            .run(&self.pool)
            .await
            .map_err(db_err)
    }
}
