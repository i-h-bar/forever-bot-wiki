//! The graceful upsert: stage everything, then restore, upsert and
//! soft-delete in one transaction, logging entity changes.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};

use sqlx::{AssertSqlSafe, PgConnection};
use wowbot_domain::CatalogData;
use wowbot_ingest_core::error::WriteError;
use wowbot_ingest_core::ports::{
    ApplySummary, CatalogWriter, FailureReason, LastRun, RunRecord, TableChanges,
};

use crate::apply_sql as q;
use crate::pool::{PgCatalog, db_err};
use crate::runs::RunCols;
use crate::stage::{Staged, stage_all};

const CHUNK: usize = 10_000;

type Changes = HashMap<(&'static str, i32), &'static str>;

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

async fn load(conn: &mut PgConnection, s: &Staged) -> Result<(), WriteError> {
    let sql = q::stage_insert(s);
    let total = s.rows();
    let mut start = 0;
    while start < total {
        let end = usize::min(start + CHUNK, total);
        let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
        for (_, values) in &s.cols {
            query = values.bind(query, start..end);
        }
        query.execute(&mut *conn).await.map_err(db_err)?;
        start = end;
    }
    Ok(())
}

async fn apply_entity(
    conn: &mut PgConnection,
    s: &Staged,
    run_id: i64,
    log: &mut Changes,
) -> Result<TableChanges, WriteError> {
    let mut t = TableChanges::default();
    let restored: Vec<i32> = sqlx::query_scalar(AssertSqlSafe(q::restore(s)))
        .bind(run_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(db_err)?;
    t.restored = count(restored.len());
    for id in restored {
        log.insert((s.table, id), "restored");
    }
    let upserted: Vec<(i32, bool)> = sqlx::query_as(AssertSqlSafe(q::entity_upsert(s)))
        .bind(run_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(db_err)?;
    for (id, inserted) in upserted {
        let change = if inserted {
            t.inserted += 1;
            "added"
        } else {
            t.changed += 1;
            "changed"
        };
        if let Entry::Vacant(e) = log.entry((s.table, id)) {
            e.insert(change);
        }
    }
    let removed: Vec<i32> = sqlx::query_scalar(AssertSqlSafe(q::soft_delete(s)))
        .bind(run_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(db_err)?;
    t.removed = count(removed.len());
    for id in removed {
        log.insert((s.table, id), "removed");
    }
    Ok(t)
}

async fn apply_child(conn: &mut PgConnection, s: &Staged) -> Result<TableChanges, WriteError> {
    let deleted = sqlx::query(AssertSqlSafe(q::child_delete(s)))
        .execute(&mut *conn)
        .await
        .map_err(db_err)?;
    let upserted: Vec<bool> = sqlx::query_scalar(AssertSqlSafe(q::child_upsert(s)))
        .fetch_all(&mut *conn)
        .await
        .map_err(db_err)?;
    let inserted = count(upserted.iter().filter(|i| **i).count());
    Ok(TableChanges {
        inserted,
        changed: count(upserted.len()) - inserted,
        removed: deleted.rows_affected(),
        restored: 0,
    })
}

fn changes_json(tables: &BTreeMap<&'static str, TableChanges>) -> serde_json::Value {
    tables
        .iter()
        .map(|(k, t)| {
            let v = serde_json::json!({
                "inserted": t.inserted, "changed": t.changed, "removed": t.removed, "restored": t.restored
            });
            ((*k).to_owned(), v)
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

impl PgCatalog {
    async fn apply_inner(
        &self,
        data: &CatalogData,
        run: &RunRecord,
    ) -> Result<ApplySummary, WriteError> {
        let staged = stage_all(data)?;
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let c = RunCols::of(run);
        let run_id: i64 = sqlx::query_scalar(
            "INSERT INTO meta.ingest_runs (outcome, forever_db_version, forever_db_client_build, wowf_build, \
             era_build, item_db_commit) VALUES ('applied', $1, $2, $3, $4, $5) RETURNING id",
        )
        .bind(c.forever_db)
        .bind(c.fdb_build)
        .bind(c.wowf)
        .bind(c.era)
        .bind(c.item_db)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;

        let truncate = q::truncate_staging(&staged);
        sqlx::query(AssertSqlSafe(truncate.as_str()))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        for s in &staged {
            load(&mut tx, s).await?;
        }

        let mut log = Changes::new();
        let mut tables = BTreeMap::new();
        for s in &staged {
            let t = if s.entity {
                apply_entity(&mut tx, s, run_id, &mut log).await?
            } else {
                apply_child(&mut tx, s).await?
            };
            tables.insert(s.table, t);
        }

        let mut entries: Vec<_> = log.into_iter().collect();
        entries.sort_unstable();
        let kinds: Vec<&str> = entries.iter().map(|((k, _), _)| *k).collect();
        let ids: Vec<i32> = entries.iter().map(|((_, id), _)| *id).collect();
        let changes: Vec<&str> = entries.iter().map(|(_, c)| *c).collect();
        sqlx::query(
            "INSERT INTO meta.catalog_change (run_id, kind, entity_id, change) \
             SELECT $1, * FROM UNNEST($2::text[], $3::int4[], $4::text[])",
        )
        .bind(run_id)
        .bind(&kinds)
        .bind(&ids)
        .bind(&changes)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

        let counts = serde_json::to_value(&data.counts().0).map_err(db_err)?;
        sqlx::query("UPDATE meta.ingest_runs SET finished_at = now(), row_counts = $2, changes = $3 WHERE id = $1")
            .bind(run_id)
            .bind(counts)
            .bind(changes_json(&tables))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        sqlx::query(AssertSqlSafe(truncate))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(ApplySummary { run_id, tables })
    }
}

impl CatalogWriter for PgCatalog {
    async fn last_successful(&self) -> Result<Option<LastRun>, WriteError> {
        self.read_last_successful().await
    }

    async fn apply(&self, data: &CatalogData, run: &RunRecord) -> Result<ApplySummary, WriteError> {
        self.apply_inner(data, run).await
    }

    async fn record_failure(
        &self,
        run: &RunRecord,
        reason: &FailureReason,
        fingerprint: &str,
    ) -> Result<bool, WriteError> {
        self.insert_failure(run, reason, fingerprint).await
    }
}
