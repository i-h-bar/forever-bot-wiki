#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};
use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};
use wowbot_adapter_polestar::{Polestar, PolestarConfig};
use wowbot_domain::{ForeverDbVersion, ItemId, NpcId, QuestId, RewardKind};
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::ports::ForeverDbSource;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/forever-db");
const ZIP: &str = "forever-db-2026.12.1.zip";

fn v(s: &str) -> ForeverDbVersion {
    ForeverDbVersion(s.to_owned())
}

/// Zips the fixture folder under `forever-db/`, replacing files named in `overrides`.
fn build_zip(overrides: &[(&str, &str)]) -> Vec<u8> {
    let mut files = vec![(
        "index.json".to_owned(),
        std::fs::read(Path::new(FIXTURES).join("index.json")).unwrap(),
    )];
    for e in std::fs::read_dir(Path::new(FIXTURES).join("data")).unwrap() {
        let e = e.unwrap();
        files.push((
            format!("data/{}", e.file_name().to_str().unwrap()),
            std::fs::read(e.path()).unwrap(),
        ));
    }
    for (name, body) in overrides {
        files.retain(|(n, _)| n != name);
        files.push(((*name).to_owned(), body.as_bytes().to_vec()));
    }
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in files {
        zip.start_file(format!("forever-db/{name}"), opts).unwrap();
        zip.write_all(&body).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn sums_for(zip: &[u8]) -> String {
    format!(
        "{}  {ZIP}\n0000  other.txt\n",
        hex::encode(Sha256::digest(zip))
    )
}

async fn server_with(zip: Vec<u8>, sums: String) -> MockServer {
    let server = MockServer::start().await;
    let base = server.uri();
    let release = serde_json::json!({
        "tag_name": "data-v2026.12.1",
        "assets": [
            {"name": ZIP, "browser_download_url": format!("{base}/dl/{ZIP}")},
            {"name": "SHA256SUMS", "browser_download_url": format!("{base}/dl/SHA256SUMS")}
        ]
    });
    Mock::given(method("GET"))
        .and(path(
            "/repos/fitzforge/polestar/releases/tags/data-v2026.12.1",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(release))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/dl/{ZIP}")))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(zip))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/dl/SHA256SUMS"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sums))
        .mount(&server)
        .await;
    server
}

fn source(server: &MockServer) -> Polestar {
    let base = Url::parse(&server.uri()).unwrap();
    Polestar::new(PolestarConfig {
        api_base: base.clone(),
        raw_base: base,
        repo: "fitzforge/polestar".into(),
        token: None,
        user_agent: "wowbot-test".into(),
        retry_delay: Duration::from_millis(1),
    })
    .unwrap()
}

#[tokio::test]
async fn latest_version_skips_non_data_tags() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/fitzforge/polestar/releases"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"tag_name": "v0.4.5.2", "assets": []},
            {"tag_name": "data-v2026.12.1", "assets": []},
            {"tag_name": "data-v2026.11.2", "assets": []}
        ])))
        .mount(&server)
        .await;
    assert_eq!(
        source(&server).latest_version().await.unwrap(),
        v("2026.12.1")
    );
}

#[tokio::test]
async fn loads_and_converts_every_table() {
    let zip = build_zip(&[]);
    let sums = sums_for(&zip);
    let server = server_with(zip, sums).await;
    let d = source(&server).load(&v("2026.12.1")).await.unwrap();
    assert_eq!(d.version, v("2026.12.1"));
    assert_eq!(d.client_build.to_string(), "1.60.1.71346");
    let odd = d
        .items
        .iter()
        .find(|i| i.id == ItemId::new(900_001))
        .unwrap();
    assert_eq!(
        odd.name.as_deref(),
        Some("Quote \" comma , back\\slash \\N 🐉")
    );
    assert!(
        d.quest_rewards
            .iter()
            .any(|r| r.count == Some(-25) && r.kind == RewardKind::Rep)
    );
    assert!(
        d.quest_rewards
            .iter()
            .any(|r| r.quest == QuestId::new(7) && r.count.is_none())
    );
    assert!(
        d.npcs
            .iter()
            .any(|n| n.id == NpcId::new(900_002) && n.name.is_none())
    );
    let q2 = d.quests.iter().find(|q| q.id == QuestId::new(2)).unwrap();
    assert_eq!(q2.races, 8_589_934_770);
    assert_eq!(d.items.len(), 4);
    assert_eq!(d.quest_steps.len(), 3);
    assert_eq!(d.item_sources.len(), 3);
    assert_eq!(d.item_sources[0].chance.map(|c| c.0), Some(66));
    assert_eq!(d.spawns.len(), 3);
    assert_eq!(d.map_frames.len(), 3);
    assert!(d.spawns.iter().all(|s| s.location.is_none()));
}

#[tokio::test]
async fn checksum_mismatch_fails() {
    let zip = build_zip(&[]);
    let sums = format!("{}  {ZIP}\n", "ab".repeat(32));
    let server = server_with(zip, sums).await;
    let err = source(&server).load(&v("2026.12.1")).await.unwrap_err();
    assert_eq!(err, SourceError::Checksum { file: ZIP.into() });
}

#[tokio::test]
async fn unknown_schema_version_fails() {
    let index = r#"{"version":"2026.12.1","clientBuild":"1.60.1.71346","schemaVersion":2}"#;
    let zip = build_zip(&[("index.json", index)]);
    let sums = sums_for(&zip);
    let server = server_with(zip, sums).await;
    let err = source(&server).load(&v("2026.12.1")).await.unwrap_err();
    assert_eq!(err, SourceError::UnsupportedSchema(2));
}

#[tokio::test]
async fn bad_enum_reports_table_and_line() {
    let spawns = "{\"id\":2,\"kind\":\"npc\",\"map\":1,\"n\":1,\"x\":1.0,\"y\":2.0}\n{\"id\":3,\"kind\":\"vehicle\",\"map\":1,\"n\":1,\"x\":1.0,\"y\":2.0}\n";
    let zip = build_zip(&[("data/spawn.jsonl", spawns)]);
    let sums = sums_for(&zip);
    let server = server_with(zip, sums).await;
    let err = source(&server).load(&v("2026.12.1")).await.unwrap_err();
    assert!(
        matches!(&err, SourceError::Parse { what, line: Some(2), .. } if what == "spawn.jsonl"),
        "{err:?}"
    );
}

#[tokio::test]
async fn retries_server_errors_then_succeeds() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/fitzforge/polestar/releases"))
        .respond_with(ResponseTemplate::new(500))
        .up_to_n_times(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/fitzforge/polestar/releases"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!([{"tag_name": "data-v2026.12.1", "assets": []}])),
        )
        .mount(&server)
        .await;
    assert_eq!(
        source(&server).latest_version().await.unwrap(),
        v("2026.12.1")
    );
}

#[tokio::test]
async fn connection_errors_name_the_cause_but_not_the_url() {
    let base = Url::parse("http://127.0.0.1:9").unwrap();
    let p = Polestar::new(PolestarConfig {
        api_base: base.clone(),
        raw_base: base,
        repo: "fitzforge/polestar".into(),
        token: None,
        user_agent: "wowbot-test".into(),
        retry_delay: Duration::from_millis(1),
    })
    .unwrap();
    let err = p.latest_version().await.unwrap_err();
    let SourceError::Http { message, .. } = err else {
        panic!("{err:?}")
    };
    assert!(!message.contains("127.0.0.1"), "{message}");
    assert!(message.to_lowercase().contains("connect"), "{message}");
}

#[tokio::test]
async fn not_found_is_not_retried() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/fitzforge/polestar/releases"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    let err = source(&server).latest_version().await.unwrap_err();
    assert!(matches!(err, SourceError::Status { status: 404, .. }));
}
