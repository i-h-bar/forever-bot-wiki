//! Postgres adapter: the catalog schema, the graceful-upsert writer and the
//! ingest run records.

mod pool;

pub use pool::PgCatalog;
