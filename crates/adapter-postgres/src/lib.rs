//! Postgres adapter: the catalog schema, the graceful-upsert writer and the
//! ingest run records.

mod apply;
mod apply_sql;
mod pool;
mod runs;
mod stage;

pub use pool::PgCatalog;
