//! Coin emojis for prices: original art, uploaded to the bot's own Discord
//! application on startup.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use twilight_http::Client;
use twilight_model::guild::Emoji;
use twilight_model::id::{
    Id,
    marker::{ApplicationMarker, EmojiMarker},
};
use wowbot_domain::Money;

/// How long startup waits for the coin emojis before carrying on without them.
pub const COIN_TIMEOUT: Duration = Duration::from_secs(10);

/// The coins' emoji names and PNG art, gold then silver then copper. The
/// version suffix lets redrawn art upload under new names.
pub const COIN_ART: [(&str, &[u8]); 3] = [
    ("coin_gold_v1", include_bytes!("../assets/coin_gold.png")),
    (
        "coin_silver_v1",
        include_bytes!("../assets/coin_silver.png"),
    ),
    (
        "coin_copper_v1",
        include_bytes!("../assets/coin_copper.png"),
    ),
];

/// The application emoji IDs of the three coins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoinEmojis {
    pub gold: Id<EmojiMarker>,
    pub silver: Id<EmojiMarker>,
    pub copper: Id<EmojiMarker>,
}

/// `30<gold> 46<silver> 31<copper>` with coin emojis, zero parts left out;
/// without coins, exactly `Money`'s plain text (`30g 46s 31c`).
#[must_use]
pub fn format_money(m: Money, coins: Option<&CoinEmojis>) -> String {
    let Some(coins) = coins else {
        return m.to_string();
    };
    let c = m.copper();
    let parts = [
        (c / 10_000, COIN_ART[0].0, coins.gold),
        (c / 100 % 100, COIN_ART[1].0, coins.silver),
        (c % 100, COIN_ART[2].0, coins.copper),
    ];
    let out: Vec<String> = parts
        .into_iter()
        .filter(|(n, _, _)| *n > 0)
        .map(|(n, name, id)| format!("{n}<:{name}:{id}>"))
        .collect();
    if out.is_empty() {
        format!("0<:{}:{}>", COIN_ART[2].0, coins.copper)
    } else {
        out.join(" ")
    }
}

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Finds or uploads the coin emojis on the bot's own application.
///
/// Any failure, or taking longer than `timeout`, gives `None` (after a
/// warning) so prices fall back to plain text; it never stops startup.
pub async fn ensure_coins(http: &Client, timeout: Duration) -> Option<CoinEmojis> {
    match tokio::time::timeout(timeout, sync(http)).await {
        Ok(Ok((coins, uploaded))) => {
            tracing::info!(uploaded, "coin emojis ready");
            Some(coins)
        }
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "coin emojis unavailable; prices use plain text");
            None
        }
        Err(_) => {
            tracing::warn!(
                timeout_ms = timeout.as_millis(),
                "coin emojis timed out; prices use plain text"
            );
            None
        }
    }
}

async fn sync(http: &Client) -> Result<(CoinEmojis, usize), BoxError> {
    let app = http.current_user_application().await?.model().await?;
    let existing = http
        .get_application_emojis(app.id)
        .await?
        .model()
        .await?
        .items;
    let [gold, silver, copper] = COIN_ART;
    let mut uploaded = 0;
    let mut get = async |(name, png): (&str, &[u8])| -> Result<Id<EmojiMarker>, BoxError> {
        let (id, new) = find_or_upload(http, app.id, &existing, name, png).await?;
        uploaded += usize::from(new);
        Ok(id)
    };
    let coins = CoinEmojis {
        gold: get(gold).await?,
        silver: get(silver).await?,
        copper: get(copper).await?,
    };
    Ok((coins, uploaded))
}

/// The emoji's ID, and whether it had to be uploaded.
async fn find_or_upload(
    http: &Client,
    app: Id<ApplicationMarker>,
    existing: &[Emoji],
    name: &str,
    png: &[u8],
) -> Result<(Id<EmojiMarker>, bool), BoxError> {
    if let Some(e) = existing.iter().find(|e| e.name == name) {
        return Ok((e.id, false));
    }
    let image = format!("data:image/png;base64,{}", STANDARD.encode(png));
    let emoji = http
        .add_application_emoji(app, name, &image)
        .await?
        .model()
        .await?;
    Ok((emoji.id, true))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing)]
    use super::COIN_ART;

    #[test]
    fn art_is_three_small_64px_pngs() {
        let names: Vec<&str> = COIN_ART.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["coin_gold_v1", "coin_silver_v1", "coin_copper_v1"]);
        for (name, png) in COIN_ART {
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "{name} is not a PNG");
            let dim =
                |at: usize| u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]);
            assert_eq!((dim(16), dim(20)), (64, 64), "{name} is not 64x64");
            assert!(png.len() < 256 * 1024, "{name} is too large for Discord");
        }
    }
}
