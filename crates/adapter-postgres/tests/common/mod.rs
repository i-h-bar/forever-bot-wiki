#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines
)]

pub mod fixture;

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
    // Docker Desktop sometimes reports a fresh container before its port
    // mapping exists when many start at once; retry a few times.
    let mut attempt = 0;
    let (container, port) = loop {
        attempt += 1;
        let container = Postgres::default().with_tag("17").start().await.unwrap();
        match container.get_host_port_ipv4(5432).await {
            Ok(port) => break (container, port),
            Err(e) if attempt < 3 => eprintln!("retrying container start: {e}"),
            Err(e) => panic!("container port never appeared: {e}"),
        }
    };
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
