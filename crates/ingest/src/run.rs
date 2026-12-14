//! One ingest run: discover, download, assemble, validate, apply.

use wowbot_domain::{CatalogData, SourceVersions};

use crate::assemble::assemble;
use crate::builds::{BuildChoice, choose_build};
use crate::error::{SourceError, WriteError};
use crate::ports::{
    Alert, Alerter, ApplySummary, CatalogWriter, ClientTablesSource, FailureReason,
    ForeverDbSource, ItemStatsSource, LootSource, Product, RunRecord, Stage,
};
use crate::validate::{ValidationError, ValidationOptions, validate};

/// Switches for one run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunOptions {
    /// Apply even when the source versions match the last successful run.
    pub force: bool,
    /// Skip the ±10% row count check.
    pub skip_count_check: bool,
}

/// What a successful run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    /// Sources unchanged since the last successful run; nothing touched.
    Unchanged(SourceVersions),
    /// The catalog was applied.
    Applied(ApplySummary),
}

/// Why a run failed.
#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    /// A source failed.
    #[error("{}: {source}", stage.as_str())]
    Source {
        /// Stage.
        stage: Stage,
        /// Error.
        source: SourceError,
    },
    /// The assembled catalog broke validation rules.
    #[error("validation failed: {}", join(.0))]
    Validation(Vec<ValidationError>),
    /// The database failed.
    #[error(transparent)]
    Write(#[from] WriteError),
}

fn join(errors: &[ValidationError]) -> String {
    errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

const fn at(stage: Stage) -> impl Fn(SourceError) -> (Stage, IngestError) {
    move |source| (stage, IngestError::Source { stage, source })
}

const fn write_at(stage: Stage) -> impl Fn(WriteError) -> (Stage, IngestError) {
    move |e| (stage, IngestError::Write(e))
}

/// The ingest use case, generic over its ports.
pub struct Ingest<F, I, C, L, W, A> {
    /// forever-db releases.
    pub forever_db: F,
    /// Polestar item database.
    pub item_db: I,
    /// Client tables.
    pub client: C,
    /// Fallback drop tables.
    pub loot: L,
    /// Catalog database.
    pub writer: W,
    /// Where failure alerts go, if anywhere.
    pub alerter: Option<A>,
}

impl<F, I, C, L, W, A> Ingest<F, I, C, L, W, A>
where
    F: ForeverDbSource,
    I: ItemStatsSource,
    C: ClientTablesSource,
    L: LootSource,
    W: CatalogWriter,
    A: Alerter,
{
    /// Runs the ingest once (spec section 9). Failures are recorded and, the
    /// first time each is seen, alerted.
    ///
    /// # Errors
    /// The first failure, by stage.
    pub async fn run(&self, opts: RunOptions) -> Result<RunOutcome, IngestError> {
        let mut record = RunRecord::default();
        match self.steps(opts, &mut record).await {
            Ok(outcome) => {
                if let Err(e) = self.writer.clear_alerts().await {
                    tracing::error!(error = %e, "could not re-arm failure alerts");
                }
                Ok(outcome)
            }
            Err((stage, error)) => {
                self.report(&record, stage, &error).await;
                Err(error)
            }
        }
    }

    async fn steps(
        &self,
        opts: RunOptions,
        record: &mut RunRecord,
    ) -> Result<RunOutcome, (Stage, IngestError)> {
        let forever_db = self
            .forever_db
            .latest_version()
            .await
            .map_err(at(Stage::Discover))?;
        let item_db = self
            .item_db
            .latest_version()
            .await
            .map_err(at(Stage::Discover))?;
        let versions = SourceVersions {
            forever_db,
            item_db,
        };
        record.versions = Some(versions.clone());
        let last = self
            .writer
            .last_successful()
            .await
            .map_err(write_at(Stage::Discover))?;
        if !opts.force && last.as_ref().is_some_and(|l| l.versions == versions) {
            tracing::info!(
                forever_db = %versions.forever_db.0,
                item_db = %versions.item_db.0,
                "sources unchanged since the last successful run"
            );
            return Ok(RunOutcome::Unchanged(versions));
        }

        let download = at(Stage::Download);
        let fdb = self
            .forever_db
            .load(&versions.forever_db)
            .await
            .map_err(&download)?;
        record.forever_db_client_build = Some(fdb.client_build.clone());
        let items = self
            .item_db
            .load(&versions.item_db)
            .await
            .map_err(&download)?;

        let wowf_builds = self
            .client
            .builds(Product::Forever)
            .await
            .map_err(&download)?;
        let wowf = choose_build(&fdb.client_build, &wowf_builds)
            .ok_or(SourceError::NoBuilds { product: "wowf" })
            .map_err(&download)?;
        if !matches!(wowf, BuildChoice::Exact(_)) {
            tracing::warn!(
                wanted = %fdb.client_build,
                using = %wowf.build(),
                "forever-db's client build is not on wago.tools; using the closest"
            );
        }
        let wowf = wowf.build().clone();
        record.wowf_build = Some(wowf.clone());
        let era_builds = self
            .client
            .builds(Product::ClassicEra)
            .await
            .map_err(&download)?;
        let era = era_builds
            .into_iter()
            .max()
            .ok_or(SourceError::NoBuilds {
                product: "wow_classic_era",
            })
            .map_err(&download)?;
        record.era_build = Some(era.clone());
        let forever_tables = self.client.load_forever(&wowf).await.map_err(&download)?;
        let era_tables = self.client.load_era(&era).await.map_err(&download)?;

        let loot = self.loot.load().await.map_err(&download)?;
        tracing::info!(origin = %loot.origin, rows = loot.sources.len(), "loaded fallback loot");

        let assembled = assemble(fdb, items, forever_tables, era_tables, loot);
        if !assembled.dropped_duplicates.is_empty() {
            tracing::warn!(dropped = ?assembled.dropped_duplicates, "dropped duplicate upstream rows");
        }
        let data: CatalogData = assembled.catalog;

        let previous = last.as_ref().map(|l| &l.counts);
        validate(
            &data,
            previous,
            ValidationOptions {
                skip_count_check: opts.skip_count_check,
            },
        )
        .map_err(|e| (Stage::Validate, IngestError::Validation(e)))?;

        let summary = self
            .writer
            .apply(&data, record)
            .await
            .map_err(write_at(Stage::Apply))?;
        Ok(RunOutcome::Applied(summary))
    }

    async fn report(&self, record: &RunRecord, stage: Stage, error: &IngestError) {
        let message = error.to_string();
        let (fdb, idb) = record.versions.as_ref().map_or(("-", "-"), |v| {
            (v.forever_db.0.as_str(), v.item_db.0.as_str())
        });
        let fingerprint = format!("{fdb}|{idb}|{}|{message}", stage.as_str());
        let reason = FailureReason {
            stage,
            message: message.clone(),
        };
        tracing::error!(stage = stage.as_str(), error = %message, "ingest failed");
        let first = match self
            .writer
            .record_failure(record, &reason, &fingerprint)
            .await
        {
            Ok(first) => first,
            Err(e) => {
                tracing::error!(error = %e, "could not record the failed run");
                false
            }
        };
        let Some(alerter) = self.alerter.as_ref().filter(|_| first) else {
            return;
        };
        let alert = Alert {
            title: format!("wowbot ingest failed at {}", stage.as_str()),
            body: format!(
                "forever-db {fdb}, item db {idb}\n{message}\n\
                 To retry after fixing: `kubectl -n wowbot create job --from=cronjob/wowbot-ingest-force manual-$(date +%Y%m%d%H%M)`"
            ),
        };
        match alerter.alert(&alert).await {
            Ok(()) => {
                if let Err(e) = self.writer.mark_alerted(&fingerprint).await {
                    tracing::error!(error = %e, "could not note the alert as sent");
                }
            }
            Err(e) => {
                tracing::error!(error = %e, "could not send the failure alert; will retry next run");
            }
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::unused_async_trait_impl,
    reason = "fakes read better as async fn"
)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use wowbot_domain::{
        ClientBuild, ForeverDbVersion, ItemDbCommit, ItemId, MapId, Npc, NpcId, Quest, QuestId,
        RowCounts, Side, SourceVersions, Spawn, SpawnKind,
    };

    use crate::error::{AlertError, SourceError, WriteError};
    use crate::ports::{
        Alert, Alerter, ApplySummary, CatalogWriter, ClientTablesSource, FailureReason,
        ForeverDbSource, ItemStatsSource, LastRun, Product, RunRecord, Stage,
    };
    use crate::records::{
        EraClientTables, FdbItem, ForeverClientTables, ForeverDbData, ItemDbData, LootData,
    };

    const SHA: &str = "a0e7745a0a2c07dce88ecc27cc72df2747655854";

    fn b(s: &str) -> ClientBuild {
        ClientBuild::parse(s).unwrap()
    }

    fn versions() -> SourceVersions {
        SourceVersions {
            forever_db: ForeverDbVersion("2026.12.1".into()),
            item_db: ItemDbCommit(SHA.into()),
        }
    }

    struct FakeFdb {
        loads: AtomicUsize,
    }

    impl ForeverDbSource for FakeFdb {
        async fn latest_version(&self) -> Result<ForeverDbVersion, SourceError> {
            Ok(ForeverDbVersion("2026.12.1".into()))
        }
        async fn load(&self, v: &ForeverDbVersion) -> Result<ForeverDbData, SourceError> {
            self.loads.fetch_add(1, Ordering::SeqCst);
            let npc = |id| Npc {
                id: NpcId::new(id),
                name: None,
                subname: None,
                level_min: None,
                level_max: None,
                rank: None,
                faction_template: None,
            };
            let quest = |id| Quest {
                id: QuestId::new(id),
                title: None,
                level: None,
                min_level: None,
                races: 0,
                classes: 0,
                side: Side::Both,
                xp: None,
                money: None,
                quest_type: None,
                zone_area: None,
                repeatable: false,
            };
            Ok(ForeverDbData {
                version: v.clone(),
                client_build: b("1.60.1.71346"),
                items: (1..=10_000)
                    .map(|i| FdbItem {
                        id: ItemId::new(i),
                        name: None,
                        quest_item: false,
                    })
                    .collect(),
                npcs: (1..=10_000).map(npc).collect(),
                objects: vec![],
                quests: (1..=4_000).map(quest).collect(),
                quest_starts: vec![],
                quest_ends: vec![],
                quest_objectives: vec![],
                quest_prereqs: vec![],
                quest_rewards: vec![],
                quest_steps: vec![],
                item_sources: vec![],
                spawns: (1..=50_000)
                    .map(|n| Spawn {
                        kind: SpawnKind::Npc,
                        entity_id: 1,
                        n,
                        map: MapId::new(0),
                        x: 0.0,
                        y: 0.0,
                        z: None,
                        location: None,
                    })
                    .collect(),
                map_frames: vec![],
            })
        }
    }

    struct FakeItems;

    impl ItemStatsSource for FakeItems {
        async fn latest_version(&self) -> Result<ItemDbCommit, SourceError> {
            Ok(ItemDbCommit(SHA.into()))
        }
        async fn load(&self, v: &ItemDbCommit) -> Result<ItemDbData, SourceError> {
            Ok(ItemDbData {
                commit: v.clone(),
                base: vec![],
                forever: vec![],
            })
        }
    }

    struct FakeClient {
        forever_builds: Vec<ClientBuild>,
        fail_forever: Option<SourceError>,
    }

    impl ClientTablesSource for FakeClient {
        async fn builds(&self, p: Product) -> Result<Vec<ClientBuild>, SourceError> {
            Ok(match p {
                Product::Forever => self.forever_builds.clone(),
                Product::ClassicEra => vec![b("1.15.8.1"), b("1.15.9.71313")],
            })
        }
        async fn load_forever(
            &self,
            build: &ClientBuild,
        ) -> Result<ForeverClientTables, SourceError> {
            if let Some(e) = &self.fail_forever {
                return Err(e.clone());
            }
            Ok(ForeverClientTables {
                build: build.clone(),
                items: vec![],
                item_classes: vec![],
                effects: vec![],
                spell_names: vec![],
                spells: vec![],
                icon_files: vec![],
                zones: vec![],
                maps: vec![],
                areas: vec![],
                factions: vec![],
            })
        }
        async fn load_era(&self, build: &ClientBuild) -> Result<EraClientTables, SourceError> {
            Ok(EraClientTables {
                build: build.clone(),
                items: vec![],
                effects: vec![],
                spell_names: vec![],
                spells: vec![],
            })
        }
    }

    #[derive(Default)]
    struct FakeWriter {
        last: Option<LastRun>,
        applies: Mutex<Vec<RunRecord>>,
        failures: Mutex<Vec<(RunRecord, FailureReason, String)>>,
        seen: Mutex<HashSet<String>>,
    }

    impl FakeWriter {
        fn apply_calls(&self) -> usize {
            self.applies.lock().unwrap().len()
        }
        fn failures(&self) -> Vec<(RunRecord, FailureReason, String)> {
            self.failures.lock().unwrap().clone()
        }
    }

    impl CatalogWriter for FakeWriter {
        async fn last_successful(&self) -> Result<Option<LastRun>, WriteError> {
            Ok(self.last.clone())
        }
        async fn apply(
            &self,
            _data: &CatalogData,
            run: &RunRecord,
        ) -> Result<ApplySummary, WriteError> {
            self.applies.lock().unwrap().push(run.clone());
            Ok(ApplySummary {
                run_id: 7,
                tables: std::collections::BTreeMap::new(),
            })
        }
        async fn record_failure(
            &self,
            run: &RunRecord,
            reason: &FailureReason,
            fingerprint: &str,
        ) -> Result<bool, WriteError> {
            self.failures.lock().unwrap().push((
                run.clone(),
                reason.clone(),
                fingerprint.to_owned(),
            ));
            Ok(!self.seen.lock().unwrap().contains(fingerprint))
        }
        async fn mark_alerted(&self, fingerprint: &str) -> Result<(), WriteError> {
            self.seen.lock().unwrap().insert(fingerprint.to_owned());
            Ok(())
        }
        async fn clear_alerts(&self) -> Result<(), WriteError> {
            self.seen.lock().unwrap().clear();
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeAlerter {
        sent: Mutex<Vec<Alert>>,
        /// How many sends fail before sends start succeeding.
        fail_first: usize,
    }

    impl FakeAlerter {
        fn sent(&self) -> Vec<Alert> {
            self.sent.lock().unwrap().clone()
        }
    }

    impl Alerter for FakeAlerter {
        async fn alert(&self, a: &Alert) -> Result<(), AlertError> {
            let mut sent = self.sent.lock().unwrap();
            sent.push(a.clone());
            if sent.len() <= self.fail_first {
                Err(AlertError("webhook down".into()))
            } else {
                Ok(())
            }
        }
    }

    struct FakeLoot;

    impl LootSource for FakeLoot {
        async fn load(&self) -> Result<LootData, SourceError> {
            Ok(LootData {
                origin: "pfQuest@test".into(),
                sources: vec![],
            })
        }
    }

    type TestIngest = Ingest<FakeFdb, FakeItems, FakeClient, FakeLoot, FakeWriter, FakeAlerter>;

    fn ingest(last: Option<LastRun>) -> TestIngest {
        Ingest {
            forever_db: FakeFdb {
                loads: AtomicUsize::new(0),
            },
            item_db: FakeItems,
            client: FakeClient {
                forever_builds: vec![b("1.60.1.71346")],
                fail_forever: None,
            },
            loot: FakeLoot,
            writer: FakeWriter {
                last,
                ..FakeWriter::default()
            },
            alerter: Some(FakeAlerter::default()),
        }
    }

    fn healthy_counts() -> RowCounts {
        RowCounts(
            [
                ("item", 10_000),
                ("npc", 10_000),
                ("quest", 4_000),
                ("spawn", 50_000),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
        )
    }

    const OPTS: RunOptions = RunOptions {
        force: false,
        skip_count_check: false,
    };

    #[tokio::test]
    async fn unchanged_versions_touch_nothing() {
        let i = ingest(Some(LastRun {
            versions: versions(),
            counts: healthy_counts(),
        }));
        let out = i.run(OPTS).await.unwrap();
        assert_eq!(out, RunOutcome::Unchanged(versions()));
        assert_eq!(i.writer.apply_calls(), 0);
        assert_eq!(i.forever_db.loads.load(Ordering::SeqCst), 0);
        assert_eq!(i.writer.failures().len(), 0);
    }

    #[tokio::test]
    async fn force_applies_even_when_unchanged() {
        let i = ingest(Some(LastRun {
            versions: versions(),
            counts: healthy_counts(),
        }));
        let out = i
            .run(RunOptions {
                force: true,
                ..OPTS
            })
            .await
            .unwrap();
        assert!(matches!(
            out,
            RunOutcome::Applied(ApplySummary { run_id: 7, .. })
        ));
        assert_eq!(i.writer.apply_calls(), 1);
    }

    #[tokio::test]
    async fn new_version_applies_with_chosen_builds() {
        let mut i = ingest(None);
        i.client.forever_builds = vec![b("1.60.1.71139"), b("1.60.1.71309"), b("1.60.1.71400")];
        i.run(OPTS).await.unwrap();
        let run = i.writer.applies.lock().unwrap()[0].clone();
        assert_eq!(run.versions, Some(versions()));
        assert_eq!(run.forever_db_client_build, Some(b("1.60.1.71346")));
        assert_eq!(run.wowf_build, Some(b("1.60.1.71309")));
        assert_eq!(run.era_build, Some(b("1.15.9.71313")));
    }

    #[tokio::test]
    async fn missing_forever_builds_fail_at_download() {
        let mut i = ingest(None);
        i.client.forever_builds = vec![];
        let e = i.run(OPTS).await.unwrap_err();
        assert!(matches!(
            e,
            IngestError::Source {
                stage: Stage::Download,
                source: SourceError::NoBuilds { product: "wowf" }
            }
        ));
    }

    #[tokio::test]
    async fn failed_download_records_and_alerts_once() {
        // Review Focus 5
        let mut i = ingest(None);
        i.client.fail_forever = Some(SourceError::Status {
            url: "https://wago.tools/db2/SpellName/csv".into(),
            status: 500,
        });
        let e1 = i.run(OPTS).await.unwrap_err();
        assert!(matches!(
            e1,
            IngestError::Source {
                stage: Stage::Download,
                ..
            }
        ));
        let e2 = i.run(OPTS).await.unwrap_err();
        assert!(matches!(e2, IngestError::Source { .. }));
        assert_eq!(i.writer.apply_calls(), 0);
        let failures = i.writer.failures();
        assert_eq!(failures.len(), 2);
        assert_eq!(failures[0].1.stage, Stage::Download);
        assert_eq!(
            failures[0].2,
            format!(
                "2026.12.1|{SHA}|download|download: https://wago.tools/db2/SpellName/csv returned HTTP 500"
            )
        );
        assert_eq!(failures[0].0.versions, Some(versions()));
        let sent = i.alerter.as_ref().unwrap().sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].title, "wowbot ingest failed at download");
        assert!(
            sent[0]
                .body
                .contains("create job --from=cronjob/wowbot-ingest-force")
        );
        assert!(sent[0].body.contains("2026.12.1") && sent[0].body.contains("HTTP 500"));
    }

    #[tokio::test]
    async fn validation_failure_is_reported_with_all_errors() {
        let mut counts = healthy_counts();
        counts.0.insert("item".into(), 1);
        counts.0.insert("npc".into(), 1);
        let old = SourceVersions {
            forever_db: ForeverDbVersion("2026.11.1".into()),
            item_db: ItemDbCommit(SHA.into()),
        };
        let i = ingest(Some(LastRun {
            versions: old,
            counts,
        }));
        let e = i.run(OPTS).await.unwrap_err();
        let IngestError::Validation(errs) = e else {
            panic!("expected validation error, got {e:?}")
        };
        assert_eq!(errs.len(), 2);
        assert_eq!(i.writer.failures()[0].1.stage, Stage::Validate);
        assert_eq!(i.writer.apply_calls(), 0);
    }

    #[tokio::test]
    async fn failed_alert_is_retried_next_run() {
        let mut i = ingest(None);
        i.alerter = Some(FakeAlerter {
            fail_first: 1,
            ..FakeAlerter::default()
        });
        i.client.fail_forever = Some(SourceError::Status {
            url: "u".into(),
            status: 503,
        });
        for _ in 0..3 {
            i.run(OPTS).await.unwrap_err();
        }
        // First send fails, second (next run) succeeds, third run stays quiet.
        assert_eq!(i.alerter.as_ref().unwrap().sent().len(), 2);
    }

    #[tokio::test]
    async fn a_successful_run_rearms_alerts() {
        let mut i = ingest(None);
        i.client.fail_forever = Some(SourceError::Status {
            url: "u".into(),
            status: 503,
        });
        i.run(OPTS).await.unwrap_err();
        i.client.fail_forever = None;
        i.run(OPTS).await.unwrap();
        i.client.fail_forever = Some(SourceError::Status {
            url: "u".into(),
            status: 503,
        });
        i.run(OPTS).await.unwrap_err();
        assert_eq!(i.alerter.as_ref().unwrap().sent().len(), 2);
    }

    #[tokio::test]
    async fn an_unchanged_run_rearms_alerts_too() {
        let i = ingest(Some(LastRun {
            versions: versions(),
            counts: healthy_counts(),
        }));
        i.writer.seen.lock().unwrap().insert("old failure".into());
        i.run(OPTS).await.unwrap();
        assert_eq!(i.writer.seen.lock().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn alert_failure_does_not_mask_the_error() {
        let mut i = ingest(None);
        i.alerter = Some(FakeAlerter {
            fail_first: 1,
            ..FakeAlerter::default()
        });
        i.client.fail_forever = Some(SourceError::Status {
            url: "u".into(),
            status: 503,
        });
        let e = i.run(OPTS).await.unwrap_err();
        assert!(matches!(
            e,
            IngestError::Source {
                stage: Stage::Download,
                source: SourceError::Status { status: 503, .. }
            }
        ));
        assert_eq!(i.alerter.as_ref().unwrap().sent().len(), 1);
    }
}
