-- Ingest bookkeeping: one row per run, the change log, and failures already alerted.
CREATE SCHEMA meta;

CREATE TABLE meta.ingest_runs (
    id                      bigserial PRIMARY KEY,
    started_at              timestamptz NOT NULL DEFAULT now(),
    finished_at             timestamptz,
    outcome                 text NOT NULL CHECK (outcome IN ('applied', 'failed')),
    forever_db_version      text,
    forever_db_client_build text,
    wowf_build              text,
    era_build               text,
    item_db_commit          text,
    stage                   text,
    error                   text,
    row_counts              jsonb,
    changes                 jsonb
);

CREATE TABLE meta.catalog_change (
    run_id    bigint NOT NULL REFERENCES meta.ingest_runs,
    kind      text NOT NULL,
    entity_id int NOT NULL,
    change    text NOT NULL CHECK (change IN ('added', 'changed', 'removed', 'restored')),
    PRIMARY KEY (run_id, kind, entity_id)
);

CREATE TABLE meta.alerted_failure (
    fingerprint text PRIMARY KEY,
    first_seen  timestamptz NOT NULL DEFAULT now()
);
