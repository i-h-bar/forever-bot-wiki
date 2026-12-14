//! The ports the ingest drives.

use std::collections::BTreeMap;
use std::future::Future;

use wowbot_domain::{
    CatalogData, ClientBuild, ForeverDbVersion, ItemDbCommit, RowCounts, SourceVersions,
};

use crate::error::{AlertError, SourceError, WriteError};
use crate::records::{EraClientTables, ForeverClientTables, ForeverDbData, ItemDbData, LootData};

/// A game product on wago.tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Product {
    /// WoW Forever (`wowf`).
    Forever,
    /// WoW Classic Era (`wow_classic_era`).
    ClassicEra,
}

/// Polestar's forever-db releases.
pub trait ForeverDbSource: Send + Sync {
    /// The newest data release.
    fn latest_version(&self) -> impl Future<Output = Result<ForeverDbVersion, SourceError>> + Send;
    /// Downloads and converts one release.
    fn load(
        &self,
        v: &ForeverDbVersion,
    ) -> impl Future<Output = Result<ForeverDbData, SourceError>> + Send;
}

/// Polestar's item database.
pub trait ItemStatsSource: Send + Sync {
    /// The newest commit touching the item database.
    fn latest_version(&self) -> impl Future<Output = Result<ItemDbCommit, SourceError>> + Send;
    /// Downloads and parses the item database at a commit.
    fn load(
        &self,
        v: &ItemDbCommit,
    ) -> impl Future<Output = Result<ItemDbData, SourceError>> + Send;
}

/// Client tables (wago.tools).
/// Fallback drop tables (Classic Era), read at a version pinned in the adapter.
pub trait LootSource: Send + Sync {
    /// Loads every NPC and object drop.
    fn load(&self) -> impl Future<Output = Result<LootData, SourceError>> + Send;
}

pub trait ClientTablesSource: Send + Sync {
    /// Builds available for a product.
    fn builds(
        &self,
        p: Product,
    ) -> impl Future<Output = Result<Vec<ClientBuild>, SourceError>> + Send;
    /// The Forever tables at a build.
    fn load_forever(
        &self,
        b: &ClientBuild,
    ) -> impl Future<Output = Result<ForeverClientTables, SourceError>> + Send;
    /// The Classic Era tables at a build.
    fn load_era(
        &self,
        b: &ClientBuild,
    ) -> impl Future<Output = Result<EraClientTables, SourceError>> + Send;
}

/// The last successful run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastRun {
    /// Versions it ingested.
    pub versions: SourceVersions,
    /// Row counts it wrote.
    pub counts: RowCounts,
}

/// What a run read, recorded with its outcome.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunRecord {
    /// Source versions, once known.
    pub versions: Option<SourceVersions>,
    /// forever-db's client build.
    pub forever_db_client_build: Option<ClientBuild>,
    /// Forever client tables build used.
    pub wowf_build: Option<ClientBuild>,
    /// Era client tables build used.
    pub era_build: Option<ClientBuild>,
}

/// Changes to one table in an apply.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TableChanges {
    /// New rows.
    pub inserted: u64,
    /// Rows whose values changed.
    pub changed: u64,
    /// Rows removed (soft-deleted for entity tables).
    pub removed: u64,
    /// Soft-deleted rows that came back.
    pub restored: u64,
}

/// The result of an apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplySummary {
    /// The run's ID.
    pub run_id: i64,
    /// Changes per table.
    pub tables: BTreeMap<&'static str, TableChanges>,
}

/// Where a run failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Finding the latest versions.
    Discover,
    /// Downloading sources.
    Download,
    /// Assembling the catalog.
    Assemble,
    /// Validating it.
    Validate,
    /// Writing it.
    Apply,
}

impl Stage {
    /// Lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Discover => "discover",
            Self::Download => "download",
            Self::Assemble => "assemble",
            Self::Validate => "validate",
            Self::Apply => "apply",
        }
    }
}

/// Why a run failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureReason {
    /// Stage.
    pub stage: Stage,
    /// Error message.
    pub message: String,
}

/// The catalog database.
pub trait CatalogWriter: Send + Sync {
    /// The last successful run, if any.
    fn last_successful(&self) -> impl Future<Output = Result<Option<LastRun>, WriteError>> + Send;
    /// Gracefully upserts the catalog in one transaction.
    fn apply(
        &self,
        data: &CatalogData,
        run: &RunRecord,
    ) -> impl Future<Output = Result<ApplySummary, WriteError>> + Send;
    /// Records a failed run; returns true unless this fingerprint has
    /// already been alerted since the last successful run.
    fn record_failure(
        &self,
        run: &RunRecord,
        reason: &FailureReason,
        fingerprint: &str,
    ) -> impl Future<Output = Result<bool, WriteError>> + Send;
    /// Notes that an alert for this fingerprint was delivered.
    fn mark_alerted(
        &self,
        fingerprint: &str,
    ) -> impl Future<Output = Result<(), WriteError>> + Send;
    /// Forgets delivered alerts, so a recurrence after a success alerts again.
    fn clear_alerts(&self) -> impl Future<Output = Result<(), WriteError>> + Send;
}

/// An operator alert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    /// Short title.
    pub title: String,
    /// Body text.
    pub body: String,
}

/// Where alerts go.
pub trait Alerter: Send + Sync {
    /// Sends an alert.
    fn alert(&self, a: &Alert) -> impl Future<Output = Result<(), AlertError>> + Send;
}
