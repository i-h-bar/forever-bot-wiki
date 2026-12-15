//! Display text shared by every renderer: tooltip lines, names, escaping.

use crate::{
    Bonding, Candidate, ChanceTenths, EffectTrigger, EntityKind, EntryRole, Hundredths, IconName,
    NpcRank, Quality, RelationEntry, Side, StatKey,
};

/// A hundredths value as a short decimal: `1000 → "10"`, `125 → "1.25"`.
#[must_use]
pub fn decimal(h: Hundredths) -> String {
    let sign = if h.get() < 0 { "-" } else { "" };
    let abs = h.get().unsigned_abs();
    let (whole, frac) = (abs / 100, abs % 100);
    if frac == 0 {
        format!("{sign}{whole}")
    } else if frac % 10 == 0 {
        format!("{sign}{whole}.{}", frac / 10)
    } else {
        format!("{sign}{whole}.{frac:02}")
    }
}

const fn school(key: StatKey) -> Option<&'static str> {
    Some(match key {
        StatKey::SpArcane => "Arcane",
        StatKey::SpFire => "Fire",
        StatKey::SpFrost => "Frost",
        StatKey::SpHoly => "Holy",
        StatKey::SpNature => "Nature",
        StatKey::SpShadow => "Shadow",
        _ => return None,
    })
}

const fn primary(key: StatKey) -> Option<&'static str> {
    Some(match key {
        StatKey::Str => "Strength",
        StatKey::Agi => "Agility",
        StatKey::Sta => "Stamina",
        StatKey::Int => "Intellect",
        StatKey::Spi => "Spirit",
        _ => return None,
    })
}

/// One tooltip line for a stat, in the game's wording.
#[must_use]
pub fn stat_line(key: StatKey, value: Hundredths) -> String {
    let v = decimal(value);
    if let Some(name) = primary(key) {
        let plus = if value.get() < 0 { "" } else { "+" };
        return format!("{plus}{v} {name}");
    }
    if let Some(school) = school(key) {
        return format!(
            "Equip: Increases damage done by {school} spells and effects by up to {v}."
        );
    }
    match key {
        StatKey::Armor => format!("{v} Armor"),
        StatKey::Health => format!("Equip: +{v} Health."),
        StatKey::Mana => format!("Equip: +{v} Mana."),
        StatKey::Ap => format!("Equip: +{v} Attack Power."),
        StatKey::Rap => format!("Equip: +{v} ranged Attack Power."),
        StatKey::Sp => format!(
            "Equip: Increases damage and healing done by magical spells and effects by up to {v}."
        ),
        StatKey::Heal => {
            format!("Equip: Increases healing done by spells and effects by up to {v}.")
        }
        StatKey::Crit => format!("Equip: Improves your chance to get a critical strike by {v}%."),
        StatKey::Hit => format!("Equip: Improves your chance to hit by {v}%."),
        StatKey::SpellCrit => {
            format!("Equip: Improves your chance to get a critical strike with spells by {v}%.")
        }
        StatKey::SpellHit => format!("Equip: Improves your chance to hit with spells by {v}%."),
        StatKey::Mp5 => format!("Equip: Restores {v} mana per 5 sec."),
        StatKey::Hp5 => format!("Equip: Restores {v} health per 5 sec."),
        StatKey::Defense => format!("Equip: Increased Defense +{v}."),
        StatKey::Dodge => format!("Equip: Increases your chance to dodge an attack by {v}%."),
        StatKey::Parry => format!("Equip: Increases your chance to parry an attack by {v}%."),
        StatKey::Block => {
            format!("Equip: Increases your chance to block attacks with a shield by {v}%.")
        }
        StatKey::BlockValue => format!("Equip: Increases the block value of your shield by {v}."),
        // Primaries and schools returned above.
        _ => format!("{} {v}", key.key()),
    }
}

/// `Use: <spell>` or `Chance on hit: <spell>`.
#[must_use]
pub fn effect_line(trigger: EffectTrigger, spell_name: &str) -> String {
    let label = match trigger {
        EffectTrigger::Use => "Use",
        EffectTrigger::ChanceOnHit => "Chance on hit",
    };
    format!("{label}: {}", escape_markdown(spell_name))
}

/// The equipment slot name for an inventory type.
#[must_use]
pub const fn inventory_type_name(t: u8) -> Option<&'static str> {
    Some(match t {
        1 => "Head",
        2 => "Neck",
        3 => "Shoulder",
        4 => "Shirt",
        5 | 20 => "Chest",
        6 => "Waist",
        7 => "Legs",
        8 => "Feet",
        9 => "Wrist",
        10 => "Hands",
        11 => "Finger",
        12 => "Trinket",
        13 => "One-Hand",
        14 | 22 => "Off Hand",
        15 | 26 => "Ranged",
        16 => "Back",
        17 => "Two-Hand",
        18 => "Bag",
        19 => "Tabard",
        21 => "Main Hand",
        23 => "Held In Off-hand",
        24 => "Projectile",
        25 => "Thrown",
        27 => "Quiver",
        28 => "Relic",
        _ => return None,
    })
}

/// The item type name, e.g. `Sword` or `Leather`.
#[must_use]
pub const fn item_type_name(class: u8, subclass: u8) -> Option<&'static str> {
    Some(match (class, subclass) {
        (2, 0 | 1) => "Axe",
        (2, 2) => "Bow",
        (2, 3) => "Gun",
        (2, 4 | 5) => "Mace",
        (2, 6) => "Polearm",
        (2, 7 | 8) => "Sword",
        (2, 10) => "Staff",
        (2, 13) => "Fist Weapon",
        (2 | 4, 0 | 14) | (15, _) => "Miscellaneous",
        (2, 15) => "Dagger",
        (2, 16) => "Thrown",
        (2, 18) => "Crossbow",
        (2, 19) => "Wand",
        (2, 20) => "Fishing Pole",
        (4, 1) => "Cloth",
        (4, 2) => "Leather",
        (4, 3) => "Mail",
        (4, 4) => "Plate",
        (4, 6) => "Shield",
        (4, 7) => "Libram",
        (4, 8) => "Idol",
        (4, 9) => "Totem",
        (0, _) => "Consumable",
        (1, _) => "Container",
        (5, _) => "Reagent",
        (6, _) => "Projectile",
        (7, _) => "Trade Goods",
        (9, _) => "Recipe",
        (11, _) => "Quiver",
        (12, _) => "Quest",
        (13, _) => "Key",
        _ => return None,
    })
}

/// The binding line.
#[must_use]
pub const fn bonding_text(b: Bonding) -> &'static str {
    match b {
        Bonding::OnPickup => "Binds when picked up",
        Bonding::OnEquip => "Binds when equipped",
        Bonding::OnUse => "Binds when used",
        Bonding::Quest => "Quest Item",
    }
}

const CLASSES: [(u32, &str); 9] = [
    (1, "Warrior"),
    (2, "Paladin"),
    (4, "Hunter"),
    (8, "Rogue"),
    (16, "Priest"),
    (64, "Shaman"),
    (128, "Mage"),
    (256, "Warlock"),
    (1024, "Druid"),
];

/// Class names for a class mask; `None` when it allows every class.
#[must_use]
pub fn class_names(mask: u32) -> Option<String> {
    let names: Vec<&str> = CLASSES
        .iter()
        .filter(|(bit, _)| mask & bit != 0)
        .map(|(_, n)| *n)
        .collect();
    (!names.is_empty() && names.len() < CLASSES.len()).then(|| names.join(", "))
}

/// A profession or skill line name.
#[must_use]
pub const fn skill_name(line: u16) -> Option<&'static str> {
    Some(match line {
        129 => "First Aid",
        164 => "Blacksmithing",
        165 => "Leatherworking",
        171 => "Alchemy",
        182 => "Herbalism",
        185 => "Cooking",
        186 => "Mining",
        197 => "Tailoring",
        202 => "Engineering",
        333 => "Enchanting",
        356 => "Fishing",
        393 => "Skinning",
        762 => "Riding",
        _ => return None,
    })
}

/// The classification shown next to an NPC's level; none for normal NPCs.
#[must_use]
pub const fn npc_rank_name(r: NpcRank) -> Option<&'static str> {
    match r {
        NpcRank::Normal => None,
        NpcRank::Elite => Some("Elite"),
        NpcRank::RareElite => Some("Rare Elite"),
        NpcRank::Boss => Some("Boss"),
        NpcRank::Rare => Some("Rare"),
    }
}

/// Which factions may take a quest.
#[must_use]
pub const fn side_name(s: Side) -> &'static str {
    match s {
        Side::Both => "Alliance & Horde",
        Side::Alliance => "Alliance",
        Side::Horde => "Horde",
    }
}

/// A game object type name, for the few types worth naming.
#[must_use]
pub const fn object_type_name(t: u32) -> Option<&'static str> {
    Some(match t {
        2 => "Quest Giver",
        3 => "Container",
        8 => "Spell Focus",
        10 => "Interactive",
        19 => "Mailbox",
        25 => "Fishing Hole",
        _ => return None,
    })
}

/// The accent colour for an item quality.
#[must_use]
pub const fn quality_colour(q: Option<Quality>) -> u32 {
    match q {
        Some(Quality::Poor) => 0x9d_9d9d,
        Some(Quality::Uncommon) => 0x1e_ff00,
        Some(Quality::Rare) => 0x00_70dd,
        Some(Quality::Epic) => 0xa3_35ee,
        Some(Quality::Legendary) => 0xff_8000,
        Some(Quality::Artifact | Quality::Heirloom) => 0xe6_cc80,
        Some(Quality::Common) | None => 0xff_ffff,
    }
}

/// The icon image on Wowhead's CDN.
#[must_use]
pub fn icon_url(icon: &IconName) -> String {
    format!(
        "https://wow.zamimg.com/images/wow/icons/large/{}.jpg",
        icon.as_str()
    )
}

/// Makes upstream text render literally: Markdown is backslash-escaped and
/// `@` gets a zero-width space so no mention can form.
#[must_use]
pub fn escape_markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '*' | '_' | '~' | '`' | '|' | '>' | '#' | '[' | ']' | '(' | ')' | '-' => {
                out.push('\\');
                out.push(c);
            }
            '@' => out.push_str("@\u{200b}"),
            _ => out.push(c),
        }
    }
    out
}

/// A level or level range: `"58"`, `"58–60"`.
#[must_use]
pub fn levels(min: Option<u16>, max: Option<u16>) -> Option<String> {
    match (min, max) {
        (Some(a), Some(b)) if a != b => Some(format!("{a}–{b}")),
        (Some(a), _) | (None, Some(a)) => Some(a.to_string()),
        (None, None) => None,
    }
}

/// A drop chance: `6.6%`, `25%`, and `<0.1%` for zero.
#[must_use]
pub fn chance_text(c: ChanceTenths) -> String {
    match (c.0 / 10, c.0 % 10) {
        (0, 0) => "<0.1%".to_owned(),
        (whole, 0) => format!("{whole}%"),
        (whole, tenth) => format!("{whole}.{tenth}%"),
    }
}

const fn role_text(r: EntryRole) -> &'static str {
    match r {
        EntryRole::Starts => "Starts",
        EntryRole::Ends => "Ends",
        EntryRole::StartsAndEnds => "Starts and ends",
        EntryRole::Choice => "Choice",
        EntryRole::Breadcrumb => "Breadcrumb",
    }
}

/// The facts about a related entity, joined with ` · `
/// (`Level 10–12 · Durotar · 6.6%`). Raw text: callers escape it for Markdown.
#[must_use]
pub fn entry_detail(e: &RelationEntry) -> String {
    let parts = [
        levels(e.level_min, e.level_max).map(|l| format!("Level {l}")),
        e.zone.clone(),
        e.count.filter(|&c| c != 1).map(|c| format!("×{c}")),
        e.role.map(|r| role_text(r).to_owned()),
        e.chance.map(chance_text),
    ];
    parts
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

const fn kind_label(k: EntityKind) -> &'static str {
    match k {
        EntityKind::Item => "Item",
        EntityKind::Quest => "Quest",
        EntityKind::Npc => "Npc",
        EntityKind::Object => "Object",
    }
}

/// The entry's name, or `<Kind> #<id>` without one. Raw text.
#[must_use]
pub fn entry_label(e: &RelationEntry) -> String {
    e.name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("{} #{}", kind_label(e.entity.kind()), e.entity.id()))
}

/// The quality's in-game name.
#[must_use]
pub const fn quality_name(q: Quality) -> &'static str {
    match q {
        Quality::Poor => "Poor",
        Quality::Common => "Common",
        Quality::Uncommon => "Uncommon",
        Quality::Rare => "Rare",
        Quality::Epic => "Epic",
        Quality::Legendary => "Legendary",
        Quality::Artifact => "Artifact",
        Quality::Heirloom => "Heirloom",
    }
}

/// What tells a candidate from others with its name, joined with ` · `
/// (`Rare · Item level 24`, `Level 62 · Darnassus`). Raw text.
#[must_use]
pub fn candidate_detail(c: &Candidate) -> String {
    [
        c.quality.map(|q| quality_name(q).to_owned()),
        c.item_level.map(|l| format!("Item level {l}")),
        levels(c.level_min, c.level_max).map(|l| format!("Level {l}")),
        c.zone.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Bonding, EffectTrigger, EntityRef, Hundredths, IconName, Money, NpcRank, Quality, Side,
        StatKey,
    };

    fn candidate(kind: EntityKind) -> Candidate {
        Candidate {
            entity: EntityRef::new(kind, 1),
            name: "X".into(),
            quality: None,
            item_level: None,
            level_min: None,
            level_max: None,
            zone: None,
        }
    }

    #[test]
    fn candidate_details_tell_namesakes_apart() {
        let item = Candidate {
            quality: Some(Quality::Rare),
            item_level: Some(24),
            ..candidate(EntityKind::Item)
        };
        let npc = Candidate {
            level_min: Some(62),
            level_max: Some(62),
            zone: Some("Darnassus".into()),
            ..candidate(EntityKind::Npc)
        };
        let roamer = Candidate {
            level_min: Some(10),
            level_max: Some(12),
            ..candidate(EntityKind::Npc)
        };
        let quest = Candidate {
            level_min: Some(17),
            level_max: Some(17),
            ..candidate(EntityKind::Quest)
        };
        let object = Candidate {
            zone: Some("Durotar".into()),
            ..candidate(EntityKind::Object)
        };
        for (c, want) in [
            (item, "Rare · Item level 24"),
            (npc, "Level 62 · Darnassus"),
            (roamer, "Level 10–12"),
            (quest, "Level 17"),
            (object, "Durotar"),
            (candidate(EntityKind::Item), ""),
        ] {
            assert_eq!(candidate_detail(&c), want);
        }
    }

    #[test]
    fn money_formats_like_the_game() {
        assert_eq!(Money(304_631).to_string(), "30g 46s 31c");
        assert_eq!(Money(61_237).to_string(), "6g 12s 37c");
        assert_eq!(Money(500).to_string(), "5s");
        assert_eq!(Money(0).to_string(), "0c");
    }

    #[test]
    fn stat_lines_match_tooltips() {
        assert_eq!(stat_line(StatKey::Str, Hundredths(1000)), "+10 Strength");
        assert_eq!(stat_line(StatKey::Spi, Hundredths(-500)), "-5 Spirit");
        assert_eq!(stat_line(StatKey::Armor, Hundredths(4500)), "45 Armor");
        assert_eq!(
            stat_line(StatKey::Crit, Hundredths(100)),
            "Equip: Improves your chance to get a critical strike by 1%."
        );
        assert_eq!(
            stat_line(StatKey::Sp, Hundredths(1800)),
            "Equip: Increases damage and healing done by magical spells and effects by up to 18."
        );
        assert_eq!(
            stat_line(StatKey::Mp5, Hundredths(300)),
            "Equip: Restores 3 mana per 5 sec."
        );
        assert_eq!(
            stat_line(StatKey::SpFire, Hundredths(1200)),
            "Equip: Increases damage done by Fire spells and effects by up to 12."
        );
        assert_eq!(
            stat_line(StatKey::Rap, Hundredths(2400)),
            "Equip: +24 ranged Attack Power."
        );
        assert_eq!(
            stat_line(StatKey::Defense, Hundredths(700)),
            "Equip: Increased Defense +7."
        );
        for k in StatKey::ALL {
            assert!(
                !stat_line(k, Hundredths(100)).starts_with(k.key()),
                "{k:?} has no template"
            );
        }
    }

    #[test]
    fn decimals_trim_trailing_zeros() {
        assert_eq!(decimal(Hundredths(1000)), "10");
        assert_eq!(decimal(Hundredths(125)), "1.25");
        assert_eq!(decimal(Hundredths(150)), "1.5");
        assert_eq!(decimal(Hundredths(-5)), "-0.05");
        assert_eq!(decimal(Hundredths(0)), "0");
    }

    #[test]
    fn effect_lines() {
        assert_eq!(effect_line(EffectTrigger::Use, "Heal"), "Use: Heal");
        assert_eq!(
            effect_line(EffectTrigger::ChanceOnHit, "Fiery *Blast*"),
            r"Chance on hit: Fiery \*Blast\*"
        );
    }

    #[test]
    fn type_names() {
        assert_eq!(inventory_type_name(13), Some("One-Hand"));
        assert_eq!(inventory_type_name(0), None);
        assert_eq!(item_type_name(2, 7), Some("Sword"));
        assert_eq!(item_type_name(4, 2), Some("Leather"));
        assert_eq!(item_type_name(2, 99), None);
        assert_eq!(item_type_name(12, 0), Some("Quest"));
        assert_eq!(bonding_text(Bonding::OnPickup), "Binds when picked up");
        assert_eq!(skill_name(164), Some("Blacksmithing"));
        assert_eq!(skill_name(1), None);
        assert_eq!(npc_rank_name(NpcRank::RareElite), Some("Rare Elite"));
        assert_eq!(npc_rank_name(NpcRank::Normal), None);
        assert_eq!(side_name(Side::Both), "Alliance & Horde");
        assert_eq!(object_type_name(3), Some("Container"));
        assert_eq!(object_type_name(99), None);
    }

    #[test]
    fn class_masks() {
        assert_eq!(class_names(1).as_deref(), Some("Warrior"));
        assert_eq!(class_names(1 | 1024).as_deref(), Some("Warrior, Druid"));
        assert_eq!(class_names(0), None);
        assert_eq!(
            class_names(1 | 2 | 4 | 8 | 16 | 64 | 128 | 256 | 1024),
            None
        );
    }

    #[test]
    fn escape_markdown_neutralises_formatting() {
        assert_eq!(escape_markdown("*a* _b_ `c`"), r"\*a\* \_b\_ \`c\`");
        assert!(!escape_markdown("<@123> @everyone").contains("<@1"));
        assert!(!escape_markdown("@everyone").starts_with("@e"));
        assert_eq!(escape_markdown("Destiny"), "Destiny");
        assert_eq!(
            escape_markdown("# head\n> quote"),
            r"\# head".to_owned() + "\n" + r"\> quote"
        );
    }

    #[test]
    fn level_ranges() {
        assert_eq!(levels(Some(58), Some(60)).as_deref(), Some("58–60"));
        assert_eq!(levels(Some(60), Some(60)).as_deref(), Some("60"));
        assert_eq!(levels(Some(60), None).as_deref(), Some("60"));
        assert_eq!(levels(None, None), None);
    }

    #[test]
    fn colours_and_icons() {
        assert_eq!(quality_colour(Some(Quality::Epic)), 0xa3_35ee);
        assert_eq!(quality_colour(Some(Quality::Heirloom)), 0xe6_cc80);
        assert_eq!(quality_colour(None), 0xff_ffff);
        assert_eq!(
            icon_url(&IconName::from_file_name("INV_Sword_23.blp").unwrap()),
            "https://wow.zamimg.com/images/wow/icons/large/inv_sword_23.jpg"
        );
    }
}
