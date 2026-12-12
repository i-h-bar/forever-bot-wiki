#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::time::Duration;

use url::Url;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};
use wowbot_adapter_polestar::{Polestar, PolestarConfig, parse_item_db};
use wowbot_domain::{
    Hundredths, ItemDbCommit, ItemId, Quality, RequiredSkill, StatKey, WeaponDamage,
};
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::ports::ItemStatsSource;

const ITEMS: &str = include_str!("fixtures/item-db/Items.lua");
const FOREVER: &str = include_str!("fixtures/item-db/Forever.lua");
const SHA: &str = "a0e7745a0a2c07dce88ecc27cc72df2747655854";

const fn parse_line(err: &SourceError) -> Option<usize> {
    match err {
        SourceError::Parse { line, .. } => *line,
        _ => None,
    }
}

#[test]
fn parses_records_and_tokens() {
    let v = parse_item_db(FOREVER, "Forever.lua").unwrap();
    let destiny = v.iter().find(|i| i.id == ItemId::new(647)).unwrap();
    assert_eq!(
        (
            destiny.inventory_type,
            destiny.item_level,
            destiny.required_level
        ),
        (17, 57, 52)
    );
    assert_eq!(
        (destiny.quality, destiny.class_id, destiny.subclass_id),
        (Quality::Epic, 2, 8)
    );
    assert_eq!(destiny.stats.values, vec![(StatKey::Str, Hundredths(1000))]);
    assert_eq!(
        destiny.stats.weapon,
        Some(WeaponDamage {
            min: 155,
            max: 233,
            speed_ms: 3600
        })
    );
    let ring = v.iter().find(|i| i.id == ItemId::new(812)).unwrap();
    assert!(ring.stats.values.contains(&(StatKey::Mp5, Hundredths(400))));
    assert!(
        ring.stats
            .values
            .contains(&(StatKey::Heal, Hundredths(15_000)))
    );
    assert_eq!(ring.stats.class_mask, Some(400));
    assert!(ring.stats.unique);
    assert_eq!(
        ring.stats.required_skill,
        Some(RequiredSkill {
            line: 182,
            rank: 100
        })
    );
    let shoulders = v.iter().find(|i| i.id == ItemId::new(867)).unwrap();
    assert!(
        shoulders
            .stats
            .values
            .contains(&(StatKey::SpellCrit, Hundredths(100)))
    );
    assert_eq!(shoulders.stats.weapon, None);
    assert!(!shoulders.stats.unique);
    assert_eq!(v.len(), 3); // leveling block ignored
}

#[test]
fn header_count_is_checked() {
    assert_eq!(parse_item_db(ITEMS, "Items.lua").unwrap().len(), 3);
    let wrong = ITEMS.replace("count = 3", "count = 4");
    let err = parse_item_db(&wrong, "Items.lua").unwrap_err();
    assert!(
        matches!(&err, SourceError::Parse { what, .. } if what == "Items.lua"),
        "{err:?}"
    );
}

#[test]
fn decimal_stats_become_hundredths() {
    let text = FOREVER.replace("crit1 spellCrit1", "crit0.57 spellCrit1");
    let v = parse_item_db(&text, "Forever.lua").unwrap();
    let shoulders = v.iter().find(|i| i.id == ItemId::new(867)).unwrap();
    assert!(
        shoulders
            .stats
            .values
            .contains(&(StatKey::Crit, Hundredths(57)))
    );
}

#[test]
fn unknown_token_fails_with_line() {
    let text = FOREVER.replace("armor86", "resFire5");
    let err = parse_item_db(&text, "Forever.lua").unwrap_err();
    assert!(
        matches!(&err, SourceError::Parse { what, .. } if what == "Forever.lua"),
        "{err:?}"
    );
    let line = parse_line(&err).unwrap();
    assert!(text.lines().nth(line - 1).unwrap().contains("resFire5"));
}

#[test]
fn weapon_tokens_must_come_together() {
    let text = FOREVER.replace(" dmax233 speed3600", "");
    assert!(parse_line(&parse_item_db(&text, "Forever.lua").unwrap_err()).is_some());
}

#[test]
fn duplicate_token_fails() {
    for dup in ["str10 str5", "str10 dmin1 dmin2", "str10 cls1 cls2"] {
        let text = FOREVER.replace("str10", dup);
        let err = parse_item_db(&text, "Forever.lua").unwrap_err();
        assert!(parse_line(&err).is_some(), "{dup}: {err:?}");
    }
    let text = FOREVER.replace("heal150 mpr4", "heal150 mpr4 mp5");
    assert!(parse_item_db(&text, "Forever.lua").is_err());
}

#[test]
fn duplicate_id_fails() {
    let text = FOREVER.replace("867\t10", "647\t10");
    assert!(parse_line(&parse_item_db(&text, "Forever.lua").unwrap_err()).is_some());
}

#[test]
fn unexpected_line_fails() {
    let text = FOREVER.replace(
        "]],\n})\n\nDB.RegisterLevelingChunks",
        "os.execute('x')\n]],\n})\n\nDB.RegisterLevelingChunks",
    );
    assert!(parse_line(&parse_item_db(&text, "Forever.lua").unwrap_err()).is_some());
}

#[test]
fn bad_quality_fails() {
    let text = FOREVER.replace("17 57 52 4 2 8 str10", "17 57 52 9 2 8 str10");
    assert!(parse_line(&parse_item_db(&text, "Forever.lua").unwrap_err()).is_some());
}

#[test]
fn missing_chunks_fail() {
    assert!(parse_item_db("-- nothing here\n", "Items.lua").is_err());
}

#[tokio::test]
async fn loads_both_files_at_the_latest_commit() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/fitzforge/polestar/commits"))
        .and(query_param("path", "addon/Polestar_ItemDB"))
        .and(query_param("per_page", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([{"sha": SHA}])))
        .mount(&server)
        .await;
    for (file, body) in [("Items.lua", ITEMS), ("Forever.lua", FOREVER)] {
        Mock::given(method("GET"))
            .and(path(format!(
                "/fitzforge/polestar/{SHA}/addon/Polestar_ItemDB/{file}"
            )))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .mount(&server)
            .await;
    }
    let base = Url::parse(&server.uri()).unwrap();
    let p = Polestar::new(PolestarConfig {
        api_base: base.clone(),
        raw_base: base,
        repo: "fitzforge/polestar".into(),
        token: None,
        user_agent: "wowbot-test".into(),
        retry_delay: Duration::from_millis(1),
    })
    .unwrap();
    let commit = p.latest_version().await.unwrap();
    assert_eq!(commit, ItemDbCommit(SHA.into()));
    let d = p.load(&commit).await.unwrap();
    assert_eq!((d.base.len(), d.forever.len()), (3, 3));
    assert_eq!(d.commit, commit);
}
