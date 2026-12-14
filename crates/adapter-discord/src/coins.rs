//! Coin emojis for prices: original art, uploaded to the bot's own Discord
//! application on startup.

/// The coins' emoji names and PNG art, gold then silver then copper. The
/// version suffix lets redrawn art upload under new names.
// Read by `ensure_coins` (next commit); the allow goes with it.
#[allow(dead_code)]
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
