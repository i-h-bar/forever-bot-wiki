//! SQL for staging loads and graceful upserts, generated from each staged
//! table's (constant) name, key and column list.

use crate::stage::Staged;

fn names(s: &Staged) -> Vec<&'static str> {
    s.cols.iter().map(|(n, _)| *n).collect()
}

fn data_cols(s: &Staged) -> Vec<&'static str> {
    names(s)
        .into_iter()
        .filter(|c| !s.key.contains(c))
        .collect()
}

fn key_match(s: &Staged, left: &str, right: &str) -> String {
    s.key
        .iter()
        .map(|k| format!("{left}.{k} = {right}.{k}"))
        .collect::<Vec<_>>()
        .join(" AND ")
}

fn update_clause(s: &Staged, extra: &str) -> String {
    let t = s.table;
    let data = data_cols(s);
    let set: Vec<String> = data
        .iter()
        .map(|c| format!("{c} = EXCLUDED.{c}"))
        .chain((!extra.is_empty()).then(|| extra.to_owned()))
        .collect();
    let old: Vec<String> = data.iter().map(|c| format!("catalog.{t}.{c}")).collect();
    let new: Vec<String> = data.iter().map(|c| format!("EXCLUDED.{c}")).collect();
    format!(
        "ON CONFLICT ({}) DO UPDATE SET {} WHERE ({}) IS DISTINCT FROM ({})",
        s.key.join(", "),
        set.join(", "),
        old.join(", "),
        new.join(", ")
    )
}

pub fn truncate_staging(tables: &[Staged]) -> String {
    let all: Vec<String> = tables
        .iter()
        .map(|s| format!("staging.{}", s.table))
        .collect();
    format!("TRUNCATE {}", all.join(", "))
}

pub fn stage_insert(s: &Staged) -> String {
    let params: Vec<String> = s
        .cols
        .iter()
        .enumerate()
        .map(|(i, (_, v))| format!("${}::{}[]", i + 1, v.pg_type()))
        .collect();
    format!(
        "INSERT INTO staging.{} ({}) SELECT * FROM UNNEST({})",
        s.table,
        names(s).join(", "),
        params.join(", ")
    )
}

/// Entity: un-remove rows that are back. `$1` is the run id.
pub fn restore(s: &Staged) -> String {
    let t = s.table;
    format!(
        "UPDATE catalog.{t} c SET removed_run = NULL, last_changed_run = $1 FROM staging.{t} s \
         WHERE {} AND c.removed_run IS NOT NULL RETURNING c.id",
        key_match(s, "c", "s")
    )
}

/// Entity: insert new rows, update rows whose values differ.
pub fn entity_upsert(s: &Staged) -> String {
    let t = s.table;
    let cols = names(s).join(", ");
    format!(
        "INSERT INTO catalog.{t} ({cols}, first_seen_run, last_changed_run) SELECT {cols}, $1, $1 FROM staging.{t} {} \
         RETURNING id, (xmax = 0) AS inserted",
        update_clause(s, "last_changed_run = $1")
    )
}

/// Entity: mark rows missing upstream as removed.
pub fn soft_delete(s: &Staged) -> String {
    let t = s.table;
    format!(
        "UPDATE catalog.{t} c SET removed_run = $1, last_changed_run = $1 WHERE c.removed_run IS NULL \
         AND NOT EXISTS (SELECT 1 FROM staging.{t} s WHERE {}) RETURNING c.id",
        key_match(s, "s", "c")
    )
}

fn parent_cols(s: &Staged) -> String {
    s.parent.map_or_else(
        || "NULL::text, NULL::int4".to_owned(),
        |(kind, id)| format!("{kind}::text, {id}"),
    )
}

/// Child: delete rows missing upstream, returning each row's parent.
pub fn child_delete(s: &Staged) -> String {
    let t = s.table;
    format!(
        "DELETE FROM catalog.{t} c WHERE NOT EXISTS (SELECT 1 FROM staging.{t} s WHERE {}) RETURNING {}",
        key_match(s, "s", "c"),
        parent_cols(s)
    )
}

/// Child: insert new rows, update rows whose values differ.
pub fn child_upsert(s: &Staged) -> String {
    let t = s.table;
    let cols = names(s).join(", ");
    let conflict = if data_cols(s).is_empty() {
        format!("ON CONFLICT ({}) DO NOTHING", s.key.join(", "))
    } else {
        update_clause(s, "")
    };
    format!(
        "INSERT INTO catalog.{t} ({cols}) SELECT {cols} FROM staging.{t} {conflict} RETURNING (xmax = 0) AS inserted, {}",
        parent_cols(s)
    )
}
