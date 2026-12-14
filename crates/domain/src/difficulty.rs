//! Quest difficulty colours by character level, as Wowhead shows them.

/// A quest log colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Difficulty {
    /// Five or more levels above the character.
    Red,
    /// Three or four levels above.
    Orange,
    /// Around the character's level.
    Yellow,
    /// Below, still giving experience.
    Green,
    /// Too low to matter.
    Gray,
}

impl Difficulty {
    /// A coloured square that renders on desktop and mobile.
    #[must_use]
    pub const fn square(self) -> &'static str {
        match self {
            Self::Red => "🟥",
            Self::Orange => "🟧",
            Self::Yellow => "🟨",
            Self::Green => "🟩",
            Self::Gray => "⬜",
        }
    }
}

/// Highest character level the bands cover.
pub const MAX_LEVEL: u8 = 60;

/// The first character level at which a quest of level `quest` is gray
/// (Wowhead's table for Classic; may exceed the level cap).
#[must_use]
pub const fn gray_from(quest: u8) -> u16 {
    let offset = match quest {
        0..=4 => 5,
        5..=13 => 6,
        14..=22 => 7,
        23..=31 => 8,
        32..=40 => 9,
        41..=49 => 10,
        50..=58 => 11,
        _ => 12,
    };
    quest as u16 + offset
}

/// The colour of a quest of level `quest` for a character of level `player`.
#[must_use]
pub fn difficulty(player: u8, quest: u8) -> Difficulty {
    let d = i32::from(quest) - i32::from(player);
    if d >= 5 {
        Difficulty::Red
    } else if d >= 3 {
        Difficulty::Orange
    } else if d >= -2 {
        Difficulty::Yellow
    } else if u16::from(player) >= gray_from(quest) {
        Difficulty::Gray
    } else {
        Difficulty::Green
    }
}

/// A run of character levels that see the same colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Band {
    /// The colour.
    pub difficulty: Difficulty,
    /// First level, inclusive.
    pub from: u8,
    /// Last level, inclusive.
    pub to: u8,
}

/// Colour bands from the quest's minimum level (or 1) up to the level cap.
#[must_use]
pub fn difficulty_bands(quest_level: u8, min_level: Option<u8>) -> Vec<Band> {
    let start = min_level.unwrap_or(1).max(1);
    let mut bands: Vec<Band> = Vec::new();
    if quest_level == 0 {
        return bands;
    }
    for p in start..=MAX_LEVEL {
        let d = difficulty(p, quest_level);
        match bands.last_mut() {
            Some(b) if b.difficulty == d => b.to = p,
            _ => bands.push(Band {
                difficulty: d,
                from: p,
                to: p,
            }),
        }
    }
    bands
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bands(q: u8, min: Option<u8>) -> Vec<(Difficulty, u8, u8)> {
        difficulty_bands(q, min)
            .iter()
            .map(|b| (b.difficulty, b.from, b.to))
            .collect()
    }

    #[test]
    fn gray_from_matches_wowheads_table() {
        for (q, g) in [
            (1, 6),
            (4, 9),
            (5, 11),
            (13, 19),
            (14, 21),
            (22, 29),
            (23, 31),
            (31, 39),
            (32, 41),
            (40, 49),
            (41, 51),
            (49, 59),
            (50, 61),
            (58, 69),
            (59, 71),
            (60, 72),
        ] {
            assert_eq!(gray_from(q), g, "q={q}");
        }
    }

    #[test]
    fn difficulty_boundaries_for_a_level_30_quest() {
        use Difficulty::*;
        for (p, want) in [
            (25, Red),
            (26, Orange),
            (27, Orange),
            (28, Yellow),
            (32, Yellow),
            (33, Green),
            (37, Green),
            (38, Gray),
            (60, Gray),
        ] {
            assert_eq!(difficulty(p, 30), want, "p={p}");
        }
    }

    #[test]
    fn bands_for_level_30_from_min_level_25() {
        use Difficulty::*;
        assert_eq!(
            bands(30, Some(25)),
            [
                (Red, 25, 25),
                (Orange, 26, 27),
                (Yellow, 28, 32),
                (Green, 33, 37),
                (Gray, 38, 60)
            ]
        );
    }

    #[test]
    fn high_level_quests_have_no_gray_band_below_61() {
        use Difficulty::*;
        assert_eq!(
            bands(50, Some(45)),
            [
                (Red, 45, 45),
                (Orange, 46, 47),
                (Yellow, 48, 52),
                (Green, 53, 60)
            ]
        );
    }

    #[test]
    fn a_level_1_quest() {
        use Difficulty::*;
        assert_eq!(
            bands(1, Some(1)),
            [(Yellow, 1, 3), (Green, 4, 5), (Gray, 6, 60)]
        );
    }

    #[test]
    fn degenerate_inputs_give_no_bands() {
        assert_eq!(difficulty_bands(0, None), []);
        assert_eq!(difficulty_bands(30, Some(61)), []);
    }

    #[test]
    fn squares() {
        assert_eq!(Difficulty::Red.square(), "🟥");
        assert_eq!(Difficulty::Gray.square(), "⬜");
    }
}
