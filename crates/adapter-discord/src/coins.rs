//! Coin emojis for prices: original art, uploaded to the bot's own Discord
//! application on startup.

use twilight_model::id::{Id, marker::EmojiMarker};
use wowbot_domain::Money;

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
