//! Items.

use crate::{Money, QuestId, SpellId};

/// Generates a `#[repr(u8)]` enum with a checked `TryFrom<u8>`.
macro_rules! u8_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $n:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum $name { $($(#[$vm])* $v = $n),* }

        impl TryFrom<u8> for $name {
            type Error = u8;
            fn try_from(v: u8) -> Result<Self, u8> {
                match v { $($n => Ok(Self::$v),)* other => Err(other) }
            }
        }
    };
}
pub(crate) use u8_enum;

u8_enum!(
    /// Item quality (rarity colour).
    Quality { Poor = 0, Common = 1, Uncommon = 2, Rare = 3, Epic = 4, Legendary = 5, Artifact = 6, Heirloom = 7 }
);

u8_enum!(
    /// How an item binds. The client's 0 ("none") maps to `Option::None`.
    Bonding { OnPickup = 1, OnEquip = 2, OnUse = 3, Quest = 4 }
);

macro_rules! stat_keys {
    ($($v:ident => $k:literal),* $(,)?) => {
        /// A stat an item can carry, in Polestar's order.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum StatKey { $($v),* }

        impl StatKey {
            /// Every stat key, in order.
            pub const ALL: [Self; 29] = [$(Self::$v),*];

            /// The Polestar key, e.g. `"spellCrit"`.
            #[must_use]
            pub const fn key(self) -> &'static str {
                match self { $(Self::$v => $k),* }
            }

            /// The inverse of [`StatKey::key`].
            #[must_use]
            pub fn from_key(key: &str) -> Option<Self> {
                match key { $($k => Some(Self::$v),)* _ => None }
            }
        }
    };
}

stat_keys!(
    Str => "str", Agi => "agi", Sta => "sta", Int => "int", Spi => "spi",
    Armor => "armor", Health => "health", Mana => "mana", Ap => "ap", Rap => "rap",
    Sp => "sp", SpArcane => "spArcane", SpFire => "spFire", SpFrost => "spFrost",
    SpHoly => "spHoly", SpNature => "spNature", SpShadow => "spShadow", Heal => "heal",
    Crit => "crit", Hit => "hit", SpellCrit => "spellCrit", SpellHit => "spellHit",
    Mp5 => "mp5", Hp5 => "hp5", Defense => "defense", Dodge => "dodge", Parry => "parry",
    Block => "block", BlockValue => "blockValue",
);

impl StatKey {
    /// Whether the value is a percentage (crit, hit, avoidance).
    #[must_use]
    pub const fn is_percent(self) -> bool {
        matches!(
            self,
            Self::Crit
                | Self::Hit
                | Self::SpellCrit
                | Self::SpellHit
                | Self::Dodge
                | Self::Parry
                | Self::Block
        )
    }
}

/// A stat value in hundredths (`0.43` is `43`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Hundredths(pub i32);

impl Hundredths {
    /// Rounds `v * 100` half away from zero; `None` if not finite or out of range.
    #[must_use]
    pub fn from_decimal(v: f64) -> Option<Self> {
        let scaled = (v * 100.0).round();
        if !scaled.is_finite() || scaled < f64::from(i32::MIN) || scaled > f64::from(i32::MAX) {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            reason = "finite and range-checked above"
        )]
        Some(Self(scaled as i32))
    }

    /// The value in hundredths.
    #[must_use]
    pub const fn get(self) -> i32 {
        self.0
    }
}

/// Weapon damage range and swing speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponDamage {
    /// Minimum damage.
    pub min: u32,
    /// Maximum damage.
    pub max: u32,
    /// Swing time in milliseconds.
    pub speed_ms: u32,
}

/// A profession or weapon skill needed to use an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequiredSkill {
    /// Skill line ID.
    pub line: u16,
    /// Required rank.
    pub rank: u16,
}

/// An item's stats as Polestar's item database records them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemStats {
    /// Stat values in source order.
    pub values: Vec<(StatKey, Hundredths)>,
    /// Weapon damage, for weapons.
    pub weapon: Option<WeaponDamage>,
    /// Unique (one equipped).
    pub unique: bool,
    /// Class restriction bit mask.
    pub class_mask: Option<u32>,
    /// Required skill.
    pub required_skill: Option<RequiredSkill>,
}

/// Which Polestar file an item's stats came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatsSource {
    /// Forever's hotfixed record.
    Forever,
    /// The Classic Era record.
    Era,
    /// No stat source knows the item.
    None,
}

impl StatsSource {
    /// Database spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forever => "forever",
            Self::Era => "era",
            Self::None => "none",
        }
    }
}

/// When an item's spell effect fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EffectTrigger {
    /// On use.
    Use,
    /// Chance on hit.
    ChanceOnHit,
}

impl EffectTrigger {
    /// Maps the client's `TriggerType`: 0 is use, 2 is chance on hit; others are not shown.
    #[must_use]
    pub const fn from_client(trigger_type: u8) -> Option<Self> {
        match trigger_type {
            0 => Some(Self::Use),
            2 => Some(Self::ChanceOnHit),
            _ => None,
        }
    }

    /// Database spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Use => "use",
            Self::ChanceOnHit => "chance_on_hit",
        }
    }
}

/// One "Use:" or "Chance on hit:" line on an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemEffectLine {
    /// Position, from 1.
    pub n: u8,
    /// When it fires.
    pub trigger: EffectTrigger,
    /// The spell.
    pub spell: SpellId,
    /// The spell's name.
    pub spell_name: String,
    /// The spell's tooltip text, filled in (`Increases Strength by 200 for 12 sec.`);
    /// `None` when the client has none or it uses tokens the ingest cannot fill.
    pub description: Option<String>,
}

/// An icon file name such as `inv_stone_06` (lowercase, no extension).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconName(String);

impl IconName {
    /// Lowercases and strips a case-insensitive `.blp` suffix; `None` if nothing remains.
    #[must_use]
    pub fn from_file_name(file: &str) -> Option<Self> {
        let lower = file.to_lowercase();
        let stem = lower.strip_suffix(".blp").unwrap_or(&lower);
        (!stem.is_empty()).then(|| Self(stem.to_owned()))
    }

    /// The icon name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An item as the bot shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// ID.
    pub id: crate::ItemId,
    /// Name.
    pub name: Option<String>,
    /// Whether it is a quest item.
    pub quest_item: bool,
    /// Inventory type (equip slot); 0 when not equippable.
    pub inventory_type: u8,
    /// Item level.
    pub item_level: Option<u16>,
    /// Required character level.
    pub required_level: Option<u8>,
    /// Quality.
    pub quality: Option<Quality>,
    /// Item class.
    pub class_id: Option<u8>,
    /// Item subclass.
    pub subclass_id: Option<u8>,
    /// Binding.
    pub bonding: Option<Bonding>,
    /// Vendor sell price.
    pub sell_price: Option<Money>,
    /// Flavour text.
    pub flavour: Option<String>,
    /// Quest this item starts.
    pub starts_quest: Option<QuestId>,
    /// Icon.
    pub icon: Option<IconName>,
    /// Stats.
    pub stats: Option<ItemStats>,
    /// Where the stats came from.
    pub stats_source: StatsSource,
    /// Use and chance-on-hit effects.
    pub effects: Vec<ItemEffectLine>,
}

impl Item {
    /// An item known only by its ID: every other field empty.
    #[must_use]
    pub const fn bare(id: crate::ItemId) -> Self {
        Self {
            id,
            name: None,
            quest_item: false,
            inventory_type: 0,
            item_level: None,
            required_level: None,
            quality: None,
            class_id: None,
            subclass_id: None,
            bonding: None,
            sell_price: None,
            flavour: None,
            starts_quest: None,
            icon: None,
            stats: None,
            stats_source: StatsSource::None,
            effects: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_keys_round_trip_through_polestar_keys() {
        for k in StatKey::ALL {
            assert_eq!(StatKey::from_key(k.key()), Some(k));
        }
        assert_eq!(StatKey::from_key("mp5"), Some(StatKey::Mp5));
        assert_eq!(StatKey::from_key("resFire"), None);
    }

    #[test]
    fn hundredths_round_half_away() {
        assert_eq!(Hundredths::from_decimal(0.43).unwrap().get(), 43);
        assert_eq!(Hundredths::from_decimal(10.0).unwrap().get(), 1000);
        assert_eq!(Hundredths::from_decimal(-0.005).unwrap().get(), -1);
        assert!(Hundredths::from_decimal(f64::NAN).is_none());
        assert!(Hundredths::from_decimal(1e300).is_none());
    }

    #[test]
    fn icon_names_are_lowercased_without_extension() {
        assert_eq!(
            IconName::from_file_name("INV_Stone_06.blp")
                .unwrap()
                .as_str(),
            "inv_stone_06"
        );
        assert_eq!(
            IconName::from_file_name("Spell_Holy_Heal.BLP")
                .unwrap()
                .as_str(),
            "spell_holy_heal"
        );
        assert!(IconName::from_file_name(".blp").is_none());
    }

    #[test]
    fn effect_triggers_map_client_values() {
        assert_eq!(EffectTrigger::from_client(0), Some(EffectTrigger::Use));
        assert_eq!(
            EffectTrigger::from_client(2),
            Some(EffectTrigger::ChanceOnHit)
        );
        assert_eq!(EffectTrigger::from_client(1), None);
    }

    #[test]
    fn quality_rejects_unknown_values() {
        assert_eq!(Quality::try_from(4), Ok(Quality::Epic));
        assert!(Quality::try_from(8).is_err());
    }
}
