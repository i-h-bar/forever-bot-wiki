#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use twilight_http::Client;
use twilight_model::id::Id;
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};
use wowbot_adapter_discord::{CoinEmojis, ensure_coins};

const EMOJIS: &str = "/api/v10/applications/42/emojis";
const TIMEOUT: Duration = Duration::from_secs(5);

fn client(proxy: String) -> Client {
    // As in the bot's main: twilight's rustls needs a process-wide provider.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    Client::builder()
        .proxy(proxy, true)
        .ratelimiter(None)
        .token("Bot test-token".into())
        .build()
}

fn emoji(name: &str, id: u64) -> Value {
    json!({ "id": id.to_string(), "name": name })
}

async fn discord() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/applications/@me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "42",
            "name": "wowbot",
            "description": "",
            "bot_public": false,
            "bot_require_code_grant": false,
            "verify_key": "k",
        })))
        .mount(&server)
        .await;
    server
}

async fn list(server: &MockServer, items: Vec<Value>) {
    Mock::given(method("GET"))
        .and(path(EMOJIS))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "items": items })))
        .mount(server)
        .await;
}

const fn all_three() -> CoinEmojis {
    CoinEmojis {
        gold: Id::new(1),
        silver: Id::new(2),
        copper: Id::new(3),
    }
}

#[tokio::test]
async fn existing_emojis_are_reused_without_uploading() {
    let server = discord().await;
    list(
        &server,
        vec![
            emoji("someone_else", 9),
            emoji("coin_gold_v1", 1),
            emoji("coin_silver_v1", 2),
            emoji("coin_copper_v1", 3),
        ],
    )
    .await;
    Mock::given(method("POST"))
        .and(path(EMOJIS))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;

    let got = ensure_coins(&client(server.address().to_string()), TIMEOUT).await;
    assert_eq!(got, Some(all_three()));
}

#[tokio::test]
async fn missing_emojis_are_uploaded() {
    let server = discord().await;
    list(&server, vec![emoji("coin_gold_v1", 1)]).await;
    for (name, id) in [("coin_silver_v1", 2), ("coin_copper_v1", 3)] {
        Mock::given(method("POST"))
            .and(path(EMOJIS))
            .and(body_string_contains(name))
            .respond_with(ResponseTemplate::new(201).set_body_json(emoji(name, id)))
            .expect(1)
            .mount(&server)
            .await;
    }

    let got = ensure_coins(&client(server.address().to_string()), TIMEOUT).await;
    assert_eq!(got, Some(all_three()));

    let posts: Vec<Request> = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.method.as_str() == "POST")
        .collect();
    assert_eq!(posts.len(), 2);
    for r in posts {
        let body: Value = serde_json::from_slice(&r.body).unwrap();
        let image = body["image"].as_str().unwrap();
        assert!(
            image.starts_with("data:image/png;base64,iVBORw0KGgo"),
            "{image:.40}"
        );
    }
}

#[tokio::test]
async fn a_failed_upload_means_no_coins() {
    let server = discord().await;
    list(&server, vec![]).await;
    Mock::given(method("POST"))
        .and(path(EMOJIS))
        .and(body_string_contains("coin_silver_v1"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "code": 50035, "message": "Invalid Form Body"
        })))
        .mount(&server)
        .await;
    for (name, id) in [("coin_gold_v1", 1), ("coin_copper_v1", 3)] {
        Mock::given(method("POST"))
            .and(path(EMOJIS))
            .and(body_string_contains(name))
            .respond_with(ResponseTemplate::new(201).set_body_json(emoji(name, id)))
            .mount(&server)
            .await;
    }

    let got = ensure_coins(&client(server.address().to_string()), TIMEOUT).await;
    assert_eq!(got, None);
}

#[tokio::test]
async fn slow_discord_gives_up_within_the_timeout() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v10/applications/@me"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(5)))
        .mount(&server)
        .await;

    let start = Instant::now();
    let got = ensure_coins(
        &client(server.address().to_string()),
        Duration::from_millis(200),
    )
    .await;
    assert_eq!(got, None);
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
}

#[tokio::test]
async fn unreachable_discord_means_no_coins() {
    // Bind and drop a listener to get a port nothing is listening on.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let got = ensure_coins(&client(format!("127.0.0.1:{port}")), TIMEOUT).await;
    assert_eq!(got, None);
}
