//! The top of a view: title, facts and (for items) the icon.

use crate::coins::{CoinEmojis, format_money};
use wowbot_domain::text::{
    bonding_text, class_names, effect_line, escape_markdown, icon_url, inventory_type_name,
    item_type_name, levels, npc_rank_name, object_type_name, side_name, skill_name, stat_line,
};
use wowbot_domain::{
    Band, EntityKind, EntityRef, EntityView, ItemView, MAX_LEVEL, NpcView, ObjectView, QuestView,
    Spawns, difficulty_bands,
};

use crate::budget::truncate_chars;

const REMOVED: &str = "No longer in the current game data.";
const STEPS_CREDIT: &str = "-# Steps: Polestar, CC BY 4.0";
const MAX_OBJECTIVES: usize = 8;
const MAX_STEPS: usize = 5;

/// Header text before it is fitted to the budget.
pub(super) struct Header {
    pub title: String,
    pub lines: Vec<String>,
    /// Kept whenever the header is shown (the steps licence credit).
    pub trailer: Option<String>,
    pub icon: Option<String>,
}

/// Upstream text, cut to `max` characters and made literal.
pub(super) fn esc(s: &str, max: usize) -> String {
    escape_markdown(&truncate_chars(s, max))
}

pub(super) const fn kind_word(k: EntityKind) -> &'static str {
    match k {
        EntityKind::Item => "Item",
        EntityKind::Quest => "Quest",
        EntityKind::Npc => "Npc",
        EntityKind::Object => "Object",
    }
}

/// The entity's escaped name, or `<Kind> #<id>`.
pub(super) fn display_name(entity: EntityRef, name: Option<&str>, max: usize) -> String {
    name.filter(|n| !n.trim().is_empty()).map_or_else(
        || format!("{} #{}", kind_word(entity.kind()), entity.id()),
        |n| esc(n, max),
    )
}

/// Non-empty parts joined with ` · `; `None` when there are none.
pub(super) fn join(parts: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let parts: Vec<String> = parts
        .into_iter()
        .flatten()
        .filter(|p| !p.trim().is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

pub(super) fn build(view: &EntityView, coins: Option<&CoinEmojis>) -> Header {
    let title = format!("### {}", display_name(view.entity(), view.name(), 150));
    let (lines, trailer, icon) = match view {
        EntityView::Item(v) => (
            item_lines(v, coins),
            None,
            v.item.icon.as_ref().map(icon_url),
        ),
        EntityView::Quest(v) => {
            let (lines, trailer) = quest_lines(v, coins);
            (lines, trailer, None)
        }
        EntityView::Npc(v) => (npc_lines(v), None, None),
        EntityView::Object(v) => (object_lines(v), None, None),
    };
    Header {
        title,
        lines,
        trailer,
        icon,
    }
}

fn item_lines(v: &ItemView, coins: Option<&CoinEmojis>) -> Vec<String> {
    let i = &v.item;
    let mut out = Vec::new();
    let item_type = i
        .class_id
        .zip(i.subclass_id)
        .and_then(|(c, s)| item_type_name(c, s));
    out.extend(join([
        i.bonding.map(|b| bonding_text(b).to_owned()),
        inventory_type_name(i.inventory_type).map(str::to_owned),
        item_type.map(str::to_owned),
    ]));
    if let Some(stats) = &i.stats {
        if let Some(w) = stats.weapon.filter(|w| w.speed_ms > 0) {
            let speed = f64::from(w.speed_ms) / 1000.0;
            let dps = f64::midpoint(f64::from(w.min), f64::from(w.max)) / speed;
            out.push(format!(
                "{} - {} Damage   Speed {speed:.2}   ({dps:.1} DPS)",
                w.min, w.max
            ));
        }
        let (base, other): (Vec<String>, Vec<String>) = stats
            .values
            .iter()
            .map(|&(k, v)| stat_line(k, v))
            .partition(|l| (l.starts_with('+') || l.starts_with('-')) && !l.contains(':'));
        out.extend(join(base.into_iter().map(Some)));
        out.extend(other);
    }
    out.extend(i.effects.iter().map(|e| {
        let text = e.description.as_deref().unwrap_or(&e.spell_name);
        effect_line(e.trigger, &truncate_chars(text, 300))
    }));
    if i.stats.as_ref().is_some_and(|s| s.unique) {
        out.push("Unique".to_owned());
    }
    out.extend(join([
        i.item_level.map(|l| format!("Item Level {l}")),
        i.required_level
            .filter(|&l| l > 0)
            .map(|l| format!("Requires Level {l}")),
        i.sell_price
            .filter(|m| m.0 > 0)
            .map(|m| format!("Vendors for {}", format_money(m, coins))),
    ]));
    if let Some(stats) = &i.stats {
        out.extend(
            stats
                .class_mask
                .and_then(class_names)
                .map(|c| format!("Classes: {c}")),
        );
        out.extend(
            stats
                .required_skill
                .and_then(|s| skill_name(s.line).map(|n| format!("Requires {n} ({})", s.rank))),
        );
    }
    out.extend(
        i.flavour
            .as_deref()
            .filter(|f| !f.trim().is_empty())
            .map(|f| format!("*\"{}\"*", esc(f, 200))),
    );
    if v.removed {
        out.push(REMOVED.to_owned());
    }
    out
}

fn band_range(b: Band, last: bool) -> String {
    if last && b.to == MAX_LEVEL && b.from < MAX_LEVEL {
        format!("{}+", b.from)
    } else if b.from == b.to {
        b.from.to_string()
    } else {
        format!("{}–{}", b.from, b.to)
    }
}

/// `Difficulty  🟥 20–25  🟧 26–27 …`; `None` without a usable quest level.
fn difficulty_line(level: Option<u16>, min_level: Option<u16>) -> Option<String> {
    let level = u8::try_from(level?).ok()?;
    let min = min_level.and_then(|m| u8::try_from(m).ok());
    let bands = difficulty_bands(level, min);
    let n = bands.len();
    let parts: Vec<String> = bands
        .into_iter()
        .enumerate()
        .map(|(i, b)| format!("{} {}", b.difficulty.square(), band_range(b, i + 1 == n)))
        .collect();
    (!parts.is_empty()).then(|| format!("Difficulty  {}", parts.join("  ")))
}

fn quest_lines(v: &QuestView, coins: Option<&CoinEmojis>) -> (Vec<String>, Option<String>) {
    let q = &v.quest;
    let mut out = Vec::new();
    out.extend(join([
        q.level.filter(|&l| l > 0).map(|l| format!("Level {l}")),
        q.min_level
            .filter(|&l| l > 0)
            .map(|l| format!("Requires {l}")),
        Some(side_name(q.side).to_owned()),
        v.zone.as_deref().map(|z| esc(z, 100)),
    ]));
    out.extend(difficulty_line(q.level, q.min_level));

    let objectives: Vec<String> = v
        .objectives
        .iter()
        .filter_map(|o| {
            let name = match (o.name.as_deref(), o.target) {
                (Some(n), _) if !n.trim().is_empty() => esc(n, 80),
                (_, Some(t)) => display_name(t, None, 80),
                _ => return None,
            };
            let count = o
                .count
                .filter(|&c| c > 1)
                .map_or_else(String::new, |c| format!(" ×{c}"));
            Some(format!("• {name}{count}"))
        })
        .collect();
    let hidden = objectives.len().saturating_sub(MAX_OBJECTIVES);
    out.extend(objectives.into_iter().take(MAX_OBJECTIVES));
    if hidden > 0 {
        out.push(format!("…and {hidden} more objectives"));
    }

    let reps = v.reputation.iter().filter_map(|r| {
        let amount = r.amount?;
        let faction = r
            .faction
            .as_deref()
            .map_or_else(|| "reputation".to_owned(), |f| esc(f, 40));
        Some(Some(format!("{amount:+} {faction}")))
    });
    let rewards = join(
        [
            q.money.filter(|m| m.0 > 0).map(|m| format_money(m, coins)),
            q.xp.filter(|&x| x > 0).map(|x| format!("{x} XP")),
        ]
        .into_iter()
        .chain(reps),
    );
    out.extend(rewards.map(|r| truncate_chars(&format!("Rewards: {r}"), 300)));

    let steps: Vec<String> = v
        .steps
        .iter()
        .filter_map(|s| s.text.as_deref().filter(|t| !t.trim().is_empty()))
        .map(|t| esc(t, 150))
        .collect();
    let hidden = steps.len().saturating_sub(MAX_STEPS);
    for (n, s) in steps.iter().take(MAX_STEPS).enumerate() {
        out.push(format!("{}. {s}", n + 1));
    }
    if hidden > 0 {
        out.push(format!("…and {hidden} more steps"));
    }
    if v.removed {
        out.push(REMOVED.to_owned());
    }
    (out, (!steps.is_empty()).then(|| STEPS_CREDIT.to_owned()))
}

fn spawn_lines(s: &Spawns) -> Vec<String> {
    let mut out: Vec<String> = s
        .shown
        .iter()
        .take(3)
        .filter_map(|l| {
            let coords = l
                .x_pct
                .zip(l.y_pct)
                .map(|(x, y)| format!("({x:.1}, {y:.1})"));
            let zone = l
                .zone
                .as_deref()
                .filter(|z| !z.trim().is_empty())
                .map(|z| esc(z, 100));
            match (zone, coords) {
                (Some(z), Some(c)) => Some(format!("{z} {c}")),
                (Some(z), None) => Some(z),
                (None, Some(c)) => Some(c),
                (None, None) => None,
            }
        })
        .collect();
    let shown = u32::try_from(s.shown.len().min(3)).unwrap_or(3);
    if s.total > shown {
        out.push(format!("{} spawns", s.total));
    }
    out
}

fn npc_lines(v: &NpcView) -> Vec<String> {
    let n = &v.npc;
    let mut out = Vec::new();
    out.extend(
        n.subname
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| format!("<{}>", esc(s, 100))),
    );
    out.extend(join([
        levels(n.level_min, n.level_max).map(|l| format!("Level {l}")),
        n.rank.and_then(npc_rank_name).map(str::to_owned),
    ]));
    out.extend(spawn_lines(&v.spawns));
    if v.removed {
        out.push(REMOVED.to_owned());
    }
    out
}

fn object_lines(v: &ObjectView) -> Vec<String> {
    let mut out = Vec::new();
    out.extend(
        v.object
            .object_type
            .and_then(object_type_name)
            .map(str::to_owned),
    );
    out.extend(spawn_lines(&v.spawns));
    if v.removed {
        out.push(REMOVED.to_owned());
    }
    out
}
