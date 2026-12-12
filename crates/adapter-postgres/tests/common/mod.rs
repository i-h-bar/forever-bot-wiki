#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::runners::AsyncRunner;
use testcontainers_modules::testcontainers::{ContainerAsync, ImageExt};
use wowbot_adapter_postgres::PgCatalog;

pub struct TestDb {
    pub container: ContainerAsync<Postgres>,
    pub catalog: PgCatalog,
    pub admin_url: String,
    pub bot_url: String,
}

/// Starts Postgres 17, creates the read-only `wowbot_bot` role, and migrates.
pub async fn test_db() -> TestDb {
    let container = Postgres::default().with_tag("17").start().await.unwrap();
    let port = container.get_host_port_ipv4(5432).await.unwrap();
    let admin_url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    let bot_url = format!("postgres://wowbot_bot:wowbot_bot@127.0.0.1:{port}/postgres");
    let admin = sqlx::PgPool::connect(&admin_url).await.unwrap();
    sqlx::query("CREATE ROLE wowbot_bot LOGIN PASSWORD 'wowbot_bot'")
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let catalog = PgCatalog::connect(&admin_url).await.unwrap();
    catalog.migrate().await.unwrap();
    TestDb {
        container,
        catalog,
        admin_url,
        bot_url,
    }
}
