#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};
use wowbot_adapter_pfquest::{COMMIT, PfQuest, PfQuestConfig};
use wowbot_domain::{ChanceTenths, ItemId, ItemSource, NpcId, SourceRef};
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::ports::LootSource;

const ITEMS: &str = r#"pfDB["items"]["data"] = {
  [5191] = { ["R"] = { [30065] = 20, }, },
}"#;
const REFLOOT: &str = r#"pfDB["refloot"]["data"] = {
  [30065] = { ["U"] = { [639] = 1, }, },
}"#;

async fn serve(server: &MockServer, file: &str, status: u16, body: &str) {
    Mock::given(method("GET"))
        .and(path(format!("/shagu/pfQuest/{COMMIT}/db/{file}")))
        .respond_with(ResponseTemplate::new(status).set_body_string(body))
        .mount(server)
        .await;
}

fn pfquest(server: &MockServer) -> PfQuest {
    PfQuest::new(PfQuestConfig {
        raw_base: Url::parse(&server.uri()).unwrap(),
        user_agent: "wowbot-test".into(),
        retry_delay: Duration::from_millis(1),
    })
    .unwrap()
}

#[tokio::test]
async fn loads_drops_at_the_pinned_commit() {
    let server = MockServer::start().await;
    serve(&server, "items.lua", 200, ITEMS).await;
    serve(&server, "refloot.lua", 200, REFLOOT).await;
    let loot = pfquest(&server).load().await.unwrap();
    assert_eq!(loot.origin, format!("pfQuest@{}", &COMMIT[..7]));
    assert_eq!(
        loot.sources,
        vec![ItemSource {
            item: ItemId::new(5191),
            from: SourceRef::Npc(NpcId::new(639)),
            chance: ChanceTenths::from_percent(20.0),
        }]
    );
}

#[tokio::test]
async fn bad_lua_names_the_file() {
    let server = MockServer::start().await;
    serve(&server, "items.lua", 200, "x = { [1] = }").await;
    serve(&server, "refloot.lua", 200, REFLOOT).await;
    let err = pfquest(&server).load().await.unwrap_err();
    assert!(
        matches!(&err, SourceError::Parse { what, .. } if what == "items.lua"),
        "{err:?}"
    );
}

#[tokio::test]
async fn server_errors_retry_then_fail() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .expect(3)
        .mount(&server)
        .await;
    let err = pfquest(&server).load().await.unwrap_err();
    assert!(
        matches!(err, SourceError::Status { status: 503, .. }),
        "{err:?}"
    );
}
