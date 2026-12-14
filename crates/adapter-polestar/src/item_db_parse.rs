//! A strict parser for Polestar's item database files. The files are Lua,
//! but only their data lines are read; nothing is executed.

use std::collections::HashSet;

use wowbot_domain::{Hundredths, ItemId, ItemStats, Quality, RequiredSkill, StatKey, WeaponDamage};
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::records::PolestarItem;

const START: &str = "DB.RegisterChunks(";
const END: &str = "})";

struct Ctx<'a> {
    file: &'a str,
    line: usize,
}

impl Ctx<'_> {
    fn err(&self, message: impl Into<String>) -> SourceError {
        SourceError::Parse {
            what: self.file.to_owned(),
            line: Some(self.line),
            message: message.into(),
        }
    }
}

fn is_chunk_header(line: &str) -> bool {
    let Some(rest) = line.strip_suffix(", [[") else {
        return false;
    };
    let mut parts = rest.split(", ");
    let num =
        |p: Option<&str>| p.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    num(parts.next()) && num(parts.next()) && parts.next().is_none()
}

/// `count = N` in the `RegisterChunks` header, if present.
fn header_count(header: &str) -> Option<usize> {
    let rest = &header[header.find("count = ")? + "count = ".len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Splits `spellCrit0.57` into `("spellCrit", "0.57")`.
fn split_token(token: &str) -> Option<(&str, &str)> {
    let at = token.find(|c: char| c.is_ascii_digit() || c == '-')?;
    let (key, value) = token.split_at(at);
    let valid_value = {
        let v = value.strip_prefix('-').unwrap_or(value);
        let mut parts = v.splitn(2, '.');
        let whole = parts.next().unwrap_or_default();
        let ok_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        ok_digits(whole) && parts.next().is_none_or(ok_digits)
    };
    (!key.is_empty() && key.bytes().all(|b| b.is_ascii_alphabetic()) && valid_value)
        .then_some((key, value))
}

fn int<T: std::str::FromStr>(ctx: &Ctx<'_>, key: &str, value: &str) -> Result<T, SourceError> {
    value
        .parse()
        .map_err(|_| ctx.err(format!("{key}: {value} is not a valid integer here")))
}

#[derive(Default)]
struct Weapon {
    min: Option<u32>,
    max: Option<u32>,
    speed: Option<u32>,
}

#[derive(Default)]
struct Skill {
    line: Option<u16>,
    rank: Option<u16>,
}

fn record(ctx: &Ctx<'_>, line: &str) -> Result<PolestarItem, SourceError> {
    let (id, entry) = line
        .split_once('\t')
        .ok_or_else(|| ctx.err("record without a tab"))?;
    let id = ItemId::new(int(ctx, "id", id)?);
    let mut fields = entry.split(' ');
    let mut next = |name: &str| {
        fields
            .next()
            .ok_or_else(|| ctx.err(format!("missing {name}")))
    };
    let inventory_type = int(ctx, "inventory type", next("inventory type")?)?;
    let item_level = int(ctx, "item level", next("item level")?)?;
    let required_level = int(ctx, "required level", next("required level")?)?;
    let quality: u8 = int(ctx, "quality", next("quality")?)?;
    let quality =
        Quality::try_from(quality).map_err(|q| ctx.err(format!("unknown quality {q}")))?;
    let class_id = int(ctx, "class", next("class")?)?;
    let subclass_id = int(ctx, "subclass", next("subclass")?)?;

    let mut stats = ItemStats::default();
    let mut weapon = Weapon::default();
    let mut skill = Skill::default();
    let mut seen = HashSet::new();
    for token in fields {
        let (key, value) =
            split_token(token).ok_or_else(|| ctx.err(format!("malformed token {token:?}")))?;
        let stat_key = match key {
            "mpr" => Some(StatKey::Mp5),
            "hpr" => Some(StatKey::Hp5),
            other => StatKey::from_key(other),
        };
        if !seen.insert(stat_key.map_or(key, |k| -> &str { k.key() })) {
            return Err(ctx.err(format!("duplicate token {token:?}")));
        }
        if let Some(stat) = stat_key {
            let v: f64 = value
                .parse()
                .map_err(|_| ctx.err(format!("bad number in {token}")))?;
            let h = Hundredths::from_decimal(v)
                .ok_or_else(|| ctx.err(format!("{token} out of range")))?;
            stats.values.push((stat, h));
            continue;
        }
        match key {
            "dmin" => weapon.min = Some(int(ctx, key, value)?),
            "dmax" => weapon.max = Some(int(ctx, key, value)?),
            "speed" => weapon.speed = Some(int(ctx, key, value)?),
            "cls" => stats.class_mask = Some(int(ctx, key, value)?),
            "uniq" if value == "1" => stats.unique = true,
            "skill" => skill.line = Some(int(ctx, key, value)?),
            "skillRank" => skill.rank = Some(int(ctx, key, value)?),
            _ => return Err(ctx.err(format!("unknown token {token:?}"))),
        }
    }
    stats.weapon = match (weapon.min, weapon.max, weapon.speed) {
        (Some(min), Some(max), Some(speed_ms)) => Some(WeaponDamage { min, max, speed_ms }),
        (None, None, None) => None,
        _ => return Err(ctx.err("dmin, dmax and speed must appear together")),
    };
    stats.required_skill = match (skill.line, skill.rank) {
        (Some(line), Some(rank)) => Some(RequiredSkill { line, rank }),
        (None, None) => None,
        _ => return Err(ctx.err("skill and skillRank must appear together")),
    };
    Ok(PolestarItem {
        id,
        inventory_type,
        item_level,
        required_level,
        quality,
        class_id,
        subclass_id,
        stats,
    })
}

/// Parses the first `DB.RegisterChunks(` block of an item database file.
///
/// # Errors
/// [`SourceError::Parse`] naming `file` and the line for anything unexpected:
/// an unknown or malformed token, a duplicate ID, a bad quality, an
/// unrecognised line, a missing block, or a record count that differs from
/// the header's `count`.
pub fn parse_item_db(text: &str, file: &str) -> Result<Vec<PolestarItem>, SourceError> {
    let lines: Vec<&str> = text.lines().collect();
    let missing = || SourceError::Parse {
        what: file.to_owned(),
        line: None,
        message: format!("no {START} block"),
    };
    let start = lines
        .iter()
        .position(|l| l.starts_with(START))
        .ok_or_else(missing)?;
    let header = lines.get(start).copied().unwrap_or_default();
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let mut closed = false;
    for (i, &line) in lines.iter().enumerate().skip(start + 1) {
        let ctx = Ctx { file, line: i + 1 };
        if line == END {
            closed = true;
            break;
        }
        if line
            .split_once('\t')
            .is_some_and(|(id, _)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        {
            let item = record(&ctx, line)?;
            if !seen.insert(item.id) {
                return Err(ctx.err(format!("duplicate item {}", item.id.get())));
            }
            items.push(item);
        } else if !(line.is_empty() || line == "]]," || is_chunk_header(line)) {
            return Err(ctx.err(format!(
                "unexpected line {:?}",
                line.chars().take(60).collect::<String>()
            )));
        }
    }
    if !closed {
        return Err(SourceError::Parse {
            what: file.to_owned(),
            line: None,
            message: format!("{START} block never closed"),
        });
    }
    if let Some(count) = header_count(header)
        && count != items.len()
    {
        return Err(SourceError::Parse {
            what: file.to_owned(),
            line: Some(start + 1),
            message: format!("header says {count} records, found {}", items.len()),
        });
    }
    Ok(items)
}
