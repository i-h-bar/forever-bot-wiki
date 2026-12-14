#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::time::Duration;

use url::Url;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};
use wowbot_adapter_wago::{Wago, WagoConfig};
use wowbot_domain::{ClientBuild, IconFileId, ItemId, SpellId};
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::ports::{ClientTablesSource, Product};
use wowbot_ingest_core::records::{ClientItemEffect, ClientSpell, ClientSpellEffect};

const FOREVER: &str = "1.60.1.71346";
const ERA: &str = "1.15.9.71313";

fn b(s: &str) -> ClientBuild {
    ClientBuild::parse(s).unwrap()
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}.csv",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

async fn serve(server: &MockServer, table: &str, build: &str, body: String) {
    Mock::given(method("GET"))
        .and(path(format!("/db2/{table}/csv")))
        .and(query_param("build", build))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(server)
        .await;
}

async fn server() -> MockServer {
    let server = MockServer::start().await;
    for t in [
        "ItemSparse",
        "Item",
        "ItemEffect",
        "ItemXItemEffect",
        "SpellName",
        "Spell",
        "SpellEffect",
        "SpellMisc",
        "SpellDuration",
        "ManifestInterfaceData",
        "UiMap",
        "Map",
        "AreaTable",
        "Faction",
    ] {
        serve(&server, t, FOREVER, fixture(t)).await;
    }
    for t in [
        "ItemSparse",
        "ItemEffect",
        "SpellName",
        "Spell",
        "SpellEffect",
        "SpellMisc",
        "SpellDuration",
    ] {
        serve(&server, t, ERA, fixture(&format!("era_{t}"))).await;
    }
    server
}

fn wago(server: &MockServer) -> Wago {
    Wago::new(WagoConfig {
        base: Url::parse(&server.uri()).unwrap(),
        user_agent: "wowbot-test".into(),
        retry_delay: Duration::from_millis(1),
    })
    .unwrap()
}

#[tokio::test]
async fn lists_builds_per_product() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/builds"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "wowf": [{"version": "1.60.1.71346", "product": "wowf"}, {"version": "1.60.1.71309"}],
            "wow_classic_era": [{"version": "1.15.9.71313"}, {"version": "not-a-build"}],
            "wow": [{"version": "12.0.0.1"}]
        })))
        .mount(&server)
        .await;
    let w = wago(&server);
    assert_eq!(
        w.builds(Product::Forever).await.unwrap(),
        vec![b("1.60.1.71346"), b("1.60.1.71309")]
    );
    assert_eq!(
        w.builds(Product::ClassicEra).await.unwrap(),
        vec![b("1.15.9.71313")]
    );
}

#[tokio::test]
async fn loads_forever_tables() {
    let server = server().await;
    let t = wago(&server).load_forever(&b(FOREVER)).await.unwrap();
    assert_eq!(t.build, b(FOREVER));
    assert_eq!(t.items.len(), 4);
    let odd = t
        .items
        .iter()
        .find(|r| r.id == ItemId::new(900_001))
        .unwrap();
    assert_eq!(odd.flavour.as_deref(), Some("He said \"hi\", then\nleft."));
    assert!(
        t.items
            .iter()
            .filter(|r| r.id != ItemId::new(900_001))
            .all(|r| r.flavour.is_none())
    );
    assert_eq!(t.item_classes.len(), 3);
    let first = &t.item_classes[0];
    assert_eq!(
        (first.id, first.class_id, first.subclass_id, first.icon_file),
        (ItemId::new(17), 4, 4, Some(IconFileId::new(132_759)))
    );
    assert_eq!(
        t.effects,
        vec![
            ClientItemEffect {
                item: ItemId::new(34_261),
                trigger_type: 0,
                spell: SpellId::new(65_183)
            },
            ClientItemEffect {
                item: ItemId::new(34_261),
                trigger_type: 0,
                spell: SpellId::new(55_884)
            },
        ]
    );
    assert_eq!(
        t.spell_names[0],
        (SpellId::new(1), "Word of Recall (OLD)".to_owned())
    );
    assert_eq!(
        t.icon_files,
        vec![
            (IconFileId::new(132_467), "INV_Axe_81.blp".to_owned()),
            (IconFileId::new(132_468), "INV_Axe_82.blp".to_owned())
        ]
    );
    assert_eq!(t.zones.len(), 3);
    assert_eq!(
        t.maps.iter().find(|m| m.id.get() == 1).unwrap().name,
        "Kalimdor"
    );
    assert_eq!(t.areas.len(), 3);
    assert_eq!(t.factions[0].name, "PLAYER, Human");
}

#[tokio::test]
async fn era_effects_use_parent_item_id() {
    let server = server().await;
    let t = wago(&server).load_era(&b(ERA)).await.unwrap();
    assert_eq!(t.items.len(), 3);
    assert_eq!(
        t.effects[0],
        ClientItemEffect {
            item: ItemId::new(899),
            trigger_type: 2,
            spell: SpellId::new(18_077)
        }
    );
    assert_eq!(t.spell_names.len(), 3);
}

#[tokio::test]
async fn spells_join_effects_and_durations_at_difficulty_zero() {
    let server = server().await;
    let t = wago(&server).load_forever(&b(FOREVER)).await.unwrap();
    let effect = |base, period_ms| ClientSpellEffect {
        index: 0,
        min_hundredths: base,
        max_hundredths: base,
        period_ms,
        chain_targets: 0,
    };
    assert_eq!(
        t.spells,
        vec![
            ClientSpell {
                id: SpellId::new(172),
                description: "Corrupts the target, causing $o1 Shadow damage over $d.".into(),
                duration_ms: Some(12_000),
                effects: vec![effect(1_000, 3_000)],
            },
            ClientSpell {
                id: SpellId::new(17_152),
                description: "Increases Strength by $s1 for $d.".into(),
                duration_ms: Some(12_000),
                effects: vec![effect(20_000, 0)],
            },
        ]
    );
    let era = wago(&server).load_era(&b(ERA)).await.unwrap();
    assert_eq!(era.spells.len(), 1);
    assert_eq!(era.spells[0].effects, vec![effect(20_000, 0)]);
}

#[tokio::test]
async fn zero_values_become_none() {
    let server = server().await;
    let t = wago(&server).load_forever(&b(FOREVER)).await.unwrap();
    let r = &t.items[0];
    assert_eq!((r.bonding, r.starts_quest), (None, None));
}

#[tokio::test]
async fn missing_column_names_the_table() {
    let server = MockServer::start().await;
    let sparse = fixture("ItemSparse").replacen(",ItemLevel,", ",Renamed,", 1);
    serve(&server, "ItemSparse", FOREVER, sparse).await;
    let err = wago(&server).load_forever(&b(FOREVER)).await.unwrap_err();
    assert!(
        matches!(&err, SourceError::Parse { what, .. } if what == "ItemSparse.csv"),
        "{err:?}"
    );
}

#[tokio::test]
async fn connection_errors_name_the_cause_but_not_the_url() {
    let w = Wago::new(WagoConfig {
        base: Url::parse("http://127.0.0.1:9").unwrap(),
        user_agent: "wowbot-test".into(),
        retry_delay: Duration::from_millis(1),
    })
    .unwrap();
    let err = w.builds(Product::Forever).await.unwrap_err();
    let SourceError::Http { url, message } = err else {
        panic!("{err:?}")
    };
    assert_eq!(url, "http://127.0.0.1:9/api/builds");
    assert!(!message.contains("127.0.0.1"), "{message}");
    assert!(message.to_lowercase().contains("connect"), "{message}");
}

#[tokio::test]
async fn persistent_server_error_fails_after_three_attempts() {
    // Review Focus 5
    let server = MockServer::start().await;
    for t in ["ItemSparse", "ItemEffect"] {
        serve(&server, t, ERA, fixture(&format!("era_{t}"))).await;
    }
    Mock::given(method("GET"))
        .and(path("/db2/SpellName/csv"))
        .respond_with(ResponseTemplate::new(500))
        .expect(3)
        .mount(&server)
        .await;
    let err = wago(&server).load_era(&b(ERA)).await.unwrap_err();
    assert!(
        matches!(err, SourceError::Status { status: 500, .. }),
        "{err:?}"
    );
}
