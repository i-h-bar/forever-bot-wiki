#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use url::Url;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};
use wowbot_adapter_alert_webhook::DiscordWebhook;
use wowbot_ingest_core::ports::{Alert, Alerter};

fn hook(server: &MockServer) -> DiscordWebhook {
    DiscordWebhook::new(
        Url::parse(&format!("{}/api/webhooks/1/abc", server.uri())).unwrap(),
        "wowbot-test",
    )
    .unwrap()
}

async fn sent_body(server: &MockServer) -> serde_json::Value {
    let reqs = server.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    serde_json::from_slice(&reqs[0].body).unwrap()
}

#[tokio::test]
async fn posts_content_without_mentions() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/webhooks/1/abc"))
        .and(header("user-agent", "wowbot-test"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let alert = Alert {
        title: "wowbot ingest failed at download".into(),
        body: "@everyone HTTP 500".into(),
    };
    hook(&server).alert(&alert).await.unwrap();
    let body = sent_body(&server).await;
    assert_eq!(
        body["content"],
        "**wowbot ingest failed at download**\n@everyone HTTP 500"
    );
    assert_eq!(body["allowed_mentions"]["parse"], serde_json::json!([]));
}

#[tokio::test]
async fn truncates_long_content() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let alert = Alert {
        title: "t".into(),
        body: "🐉".repeat(5_000),
    };
    hook(&server).alert(&alert).await.unwrap();
    let content = sent_body(&server).await["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(content.chars().count(), 2_000);
    assert!(content.ends_with('…'));
    assert!(content.starts_with("**t**\n🐉"));
}

#[tokio::test]
async fn short_content_is_untouched() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let body = "x".repeat(2_000 - "**t**\n".len());
    hook(&server)
        .alert(&Alert {
            title: "t".into(),
            body: body.clone(),
        })
        .await
        .unwrap();
    let content = sent_body(&server).await["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(content, format!("**t**\n{body}"));
}

#[tokio::test]
async fn non_success_is_an_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    assert!(
        hook(&server)
            .alert(&Alert {
                title: "t".into(),
                body: "b".into()
            })
            .await
            .is_err()
    );
}
