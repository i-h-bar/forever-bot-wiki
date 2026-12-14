#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

#[tokio::test]
async fn migrations_apply_twice_cleanly() {
    let db = common::test_db().await;
    db.catalog.migrate().await.unwrap();
}

/// `CloudNativePG` creates the database with CONNECT revoked from PUBLIC, so
/// the bot role needs its own grant to log in at all.
#[tokio::test]
async fn bot_role_connects_without_public_connect() {
    let db = common::test_db().await;
    let admin = sqlx::PgPool::connect(&db.admin_url).await.unwrap();
    sqlx::query("REVOKE CONNECT ON DATABASE postgres FROM PUBLIC")
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let bot = sqlx::PgPool::connect(&db.bot_url).await.unwrap();
    let one: i32 = sqlx::query_scalar("SELECT 1")
        .fetch_one(&bot)
        .await
        .unwrap();
    assert_eq!(one, 1);
}

#[tokio::test]
async fn bot_role_can_read_catalog_only() {
    let db = common::test_db().await;
    let bot = sqlx::PgPool::connect(&db.bot_url).await.unwrap();
    for table in [
        "item",
        "item_stat",
        "spawn",
        "quest",
        "quest_reward",
        "zone",
    ] {
        let sql = format!("select count(*) from catalog.{table}");
        assert!(
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&bot)
                .await
                .is_ok(),
            "{table}"
        );
    }
    assert!(
        sqlx::query("insert into catalog.area (id, name) values (1, 'x')")
            .execute(&bot)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("select count(*) from staging.item")
            .execute(&bot)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("select count(*) from meta.ingest_runs")
            .execute(&bot)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn wide_values_fit() {
    let db = common::test_db().await;
    let admin = sqlx::PgPool::connect(&db.admin_url).await.unwrap();
    sqlx::query(
        "insert into catalog.quest (id, races, classes, side, repeatable, first_seen_run, last_changed_run) \
         values (2, 12884902139, 0, 0, false, 1, 1)",
    )
    .execute(&admin)
    .await
    .unwrap();
    sqlx::query("insert into catalog.quest_reward (quest_id, kind, entity_id, count) values (2, 'rep', 72, null)")
        .execute(&admin)
        .await
        .unwrap();
}
