//! `meta.ingest_runs`: the last successful run and failed runs.

use sqlx::Row;
use wowbot_domain::{ForeverDbVersion, ItemDbCommit, RowCounts, SourceVersions};
use wowbot_ingest_core::error::WriteError;
use wowbot_ingest_core::ports::{FailureReason, LastRun, RunRecord};

use crate::pool::{PgCatalog, db_err};

/// The text columns describing what a run read.
pub struct RunCols {
    pub forever_db: Option<String>,
    pub item_db: Option<String>,
    pub fdb_build: Option<String>,
    pub wowf: Option<String>,
    pub era: Option<String>,
}

impl RunCols {
    pub fn of(run: &RunRecord) -> Self {
        Self {
            forever_db: run.versions.as_ref().map(|v| v.forever_db.0.clone()),
            item_db: run.versions.as_ref().map(|v| v.item_db.0.clone()),
            fdb_build: run
                .forever_db_client_build
                .as_ref()
                .map(ToString::to_string),
            wowf: run.wowf_build.as_ref().map(ToString::to_string),
            era: run.era_build.as_ref().map(ToString::to_string),
        }
    }
}

fn counts_from_json(v: &serde_json::Value) -> Result<RowCounts, WriteError> {
    let obj = v
        .as_object()
        .ok_or_else(|| WriteError("row_counts is not an object".into()))?;
    obj.iter()
        .map(|(k, n)| {
            n.as_u64()
                .map(|n| (k.clone(), n))
                .ok_or_else(|| WriteError(format!("row_counts.{k} is not a count")))
        })
        .collect::<Result<_, _>>()
        .map(RowCounts)
}

impl PgCatalog {
    pub(crate) async fn read_last_successful(&self) -> Result<Option<LastRun>, WriteError> {
        let row = sqlx::query(
            "SELECT forever_db_version, item_db_commit, row_counts FROM meta.ingest_runs \
             WHERE outcome = 'applied' ORDER BY id DESC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(db_err)?;
        let Some(row) = row else { return Ok(None) };
        let fdb: Option<String> = row.try_get(0).map_err(db_err)?;
        let idb: Option<String> = row.try_get(1).map_err(db_err)?;
        let counts: Option<serde_json::Value> = row.try_get(2).map_err(db_err)?;
        let item_db = idb
            .as_deref()
            .and_then(ItemDbCommit::parse)
            .ok_or_else(|| WriteError("last applied run has no item db commit".into()))?;
        let forever_db = fdb
            .map(ForeverDbVersion)
            .ok_or_else(|| WriteError("last applied run has no forever-db version".into()))?;
        let counts = counts
            .as_ref()
            .map(counts_from_json)
            .transpose()?
            .unwrap_or_default();
        Ok(Some(LastRun {
            versions: SourceVersions {
                forever_db,
                item_db,
            },
            counts,
        }))
    }

    pub(crate) async fn insert_failure(
        &self,
        run: &RunRecord,
        reason: &FailureReason,
        fingerprint: &str,
    ) -> Result<bool, WriteError> {
        let c = RunCols::of(run);
        sqlx::query(
            "INSERT INTO meta.ingest_runs (finished_at, outcome, forever_db_version, forever_db_client_build, \
             wowf_build, era_build, item_db_commit, stage, error) \
             VALUES (now(), 'failed', $1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(c.forever_db)
        .bind(c.fdb_build)
        .bind(c.wowf)
        .bind(c.era)
        .bind(c.item_db)
        .bind(reason.stage.as_str())
        .bind(&reason.message)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        let alerted: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM meta.alerted_failure WHERE fingerprint = $1)",
        )
        .bind(fingerprint)
        .fetch_one(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(!alerted)
    }

    pub(crate) async fn insert_alerted(&self, fingerprint: &str) -> Result<(), WriteError> {
        sqlx::query(
            "INSERT INTO meta.alerted_failure (fingerprint) VALUES ($1) ON CONFLICT DO NOTHING",
        )
        .bind(fingerprint)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub(crate) async fn delete_alerted(&self) -> Result<(), WriteError> {
        sqlx::query("DELETE FROM meta.alerted_failure")
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }
}
