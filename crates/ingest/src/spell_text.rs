//! Fills in spell description templates such as `Increases Strength by $s1 for $d.`
//!
//! It covers the subset of tokens item effects use, the way the game's tooltips fill them.
//! Anything outside that subset yields `None`, so callers fall back to the
//! spell's name instead of showing a half-filled template.

use std::collections::HashMap;

use wowbot_domain::SpellId;

use crate::records::{ClientSpell, ClientSpellEffect};

/// How deep `$@spelldesc` may nest.
const MAX_DEPTH: usize = 4;

/// Spells and names to fill templates from.
pub struct Spellbook<'a> {
    spells: &'a HashMap<SpellId, ClientSpell>,
    names: &'a HashMap<SpellId, String>,
}

impl<'a> Spellbook<'a> {
    /// A spellbook over `spells` and `names`.
    #[must_use]
    pub const fn new(
        spells: &'a HashMap<SpellId, ClientSpell>,
        names: &'a HashMap<SpellId, String>,
    ) -> Self {
        Self { spells, names }
    }

    /// The spell's description with every token filled in, on one line;
    /// `None` when it has none or uses a token this module does not support.
    #[must_use]
    pub fn describe(&self, id: SpellId) -> Option<String> {
        let text = self.fill(id, &mut Vec::new())?;
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!line.is_empty()).then_some(line)
    }

    fn fill(&self, id: SpellId, seen: &mut Vec<SpellId>) -> Option<String> {
        if seen.contains(&id) || seen.len() >= MAX_DEPTH {
            return None;
        }
        let spell = self.spells.get(&id)?;
        seen.push(id);
        let filled = Template::new(self, spell, &spell.description).run(seen);
        seen.pop();
        filled
    }
}

/// A token's value: a plain number, a range, or a duration in seconds.
#[derive(Clone, Copy)]
enum Value {
    Num(f64),
    Range(f64, f64),
    Secs(f64),
}

impl Value {
    /// The value inside arithmetic: a range counts as its midpoint.
    const fn num(self) -> f64 {
        match self {
            Self::Num(v) | Self::Secs(v) => v,
            Self::Range(lo, hi) => f64::midpoint(lo, hi),
        }
    }

    fn text(self) -> Option<String> {
        match self {
            Self::Num(v) => Some(number(v)),
            Self::Range(lo, hi) if near(lo, hi) => Some(number(lo)),
            Self::Range(lo, hi) => Some(format!("{} to {}", number(lo), number(hi))),
            Self::Secs(s) => duration(s),
        }
    }
}

struct Template<'b, 'a> {
    book: &'b Spellbook<'a>,
    spell: &'b ClientSpell,
    chars: Vec<char>,
    pos: usize,
    out: String,
    /// The last number written, for `$l` plurals.
    last: Option<f64>,
}

impl<'b, 'a> Template<'b, 'a> {
    fn new(book: &'b Spellbook<'a>, spell: &'b ClientSpell, text: &str) -> Self {
        Self {
            book,
            spell,
            chars: text.chars().collect(),
            pos: 0,
            out: String::new(),
            last: None,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn eat(&mut self, want: char) -> Option<()> {
        (self.bump()? == want).then_some(())
    }

    fn take_while(&mut self, keep: impl Fn(char) -> bool) -> String {
        let mut s = String::new();
        while let Some(c) = self.peek().filter(|&c| keep(c)) {
            s.push(c);
            self.pos += 1;
        }
        s
    }

    /// Text up to (not including) `end`, consuming `end`.
    fn take_until(&mut self, end: char) -> Option<String> {
        let s = self.take_while(|c| c != end);
        self.eat(end)?;
        Some(s)
    }

    fn number(&mut self) -> Option<u32> {
        self.take_while(|c| c.is_ascii_digit()).parse().ok()
    }

    fn run(mut self, seen: &mut Vec<SpellId>) -> Option<String> {
        while let Some(c) = self.bump() {
            match c {
                '$' => self.token(seen)?,
                '|' => self.escape()?,
                _ => self.out.push(c),
            }
        }
        Some(self.out)
    }

    fn write(&mut self, v: Value) -> Option<()> {
        self.out.push_str(&v.text()?);
        self.last = Some(v.num());
        Some(())
    }

    fn token(&mut self, seen: &mut Vec<SpellId>) -> Option<()> {
        match self.peek()? {
            '{' => {
                self.pos += 1;
                let expr = self.take_until('}')?;
                let decimals = if self.peek() == Some('.')
                    && self
                        .chars
                        .get(self.pos + 1)
                        .is_some_and(char::is_ascii_digit)
                {
                    self.pos += 1;
                    self.bump()?.to_digit(10)?
                } else {
                    0
                };
                let v = arithmetic(&self.substitute(&expr)?)?;
                self.out.push_str(&fixed(v, decimals));
                self.last = Some(v);
            }
            '@' => {
                self.pos += 1;
                let word = self.take_while(|c| c.is_ascii_alphabetic());
                let id = SpellId::new(self.number()?);
                let text = match word.as_str() {
                    "spelldesc" => self.book.fill(id, seen)?,
                    "spellname" => self.book.names.get(&id)?.clone(),
                    _ => return None,
                };
                self.out.push_str(&text);
            }
            op @ ('/' | '*') => {
                self.pos += 1;
                let n = f64::from(self.number()?);
                self.eat(';')?;
                let v = self.value()?.num();
                let v = if op == '/' { v / n } else { v * n };
                self.write(Value::Num(v).finite()?)?;
            }
            'l' | 'L' => {
                self.pos += 1;
                let body = self.take_until(';')?;
                let (one, many) = body.split_once(':')?;
                let pick = if self.last.is_some_and(|v| near(v, 1.0)) {
                    one
                } else {
                    many
                };
                self.out.push_str(pick);
            }
            'g' | 'G' => {
                self.pos += 1;
                let body = self.take_until(';')?;
                let (male, female) = body.split_once(':')?;
                self.out.push_str(male);
                self.out.push('/');
                self.out.push_str(female);
            }
            _ => {
                let v = self.value()?;
                self.write(v)?;
            }
        }
        Some(())
    }

    /// `[spell id]letter[effect index]`, as in `$s1`, `$d` or `$12345o2`.
    fn value(&mut self) -> Option<Value> {
        let spell = match self.number() {
            Some(id) => self.book.spells.get(&SpellId::new(id))?,
            None => self.spell,
        };
        let letter = self.bump()?;
        let index = match self.peek().and_then(|c| c.to_digit(10)) {
            Some(d) => {
                self.pos += 1;
                d
            }
            None => 1,
        };
        let effect = || {
            let i = u8::try_from(index.checked_sub(1)?).ok()?;
            spell.effects.iter().find(|e| e.index == i)
        };
        let secs = || spell.duration_ms.map(|ms| f64::from(ms) / 1000.0);
        Some(match letter {
            's' => {
                let e = effect()?;
                let (lo, hi) = (hundredths(e.min_hundredths), hundredths(e.max_hundredths));
                Value::Range(lo.min(hi), lo.max(hi))
            }
            'm' => Value::Num(hundredths(effect()?.min_hundredths)),
            'M' => Value::Num(hundredths(effect()?.max_hundredths)),
            'o' => {
                let e = effect()?;
                let ticks = (f64::from(spell.duration_ms?) / f64::from(e.period_ms)).floor();
                Value::Num(points(e) * ticks).finite()?
            }
            't' => {
                let e = effect()?;
                (e.period_ms > 0).then(|| Value::Num(f64::from(e.period_ms) / 1000.0))?
            }
            'd' => Value::Secs(secs()?),
            'x' => Value::Num(f64::from(effect()?.chain_targets)),
            _ => return None,
        })
    }

    /// `expr` with every `$` token replaced by its number.
    fn substitute(&self, expr: &str) -> Option<String> {
        let mut t = Template::new(self.book, self.spell, expr);
        let mut s = String::new();
        while let Some(c) = t.bump() {
            if c == '$' {
                s.push_str(&t.value()?.num().to_string());
            } else {
                s.push(c);
            }
        }
        Some(s)
    }

    /// `|cAARRGGBB`, `|cnNAME:` and `|r` colour codes vanish; `|n` is a line break.
    fn escape(&mut self) -> Option<()> {
        match self.bump()? {
            'c' if self.peek() == Some('n') => {
                self.take_until(':')?;
            }
            'c' => {
                let hex = self.take_while(|c| c.is_ascii_hexdigit());
                (hex.len() == 8).then_some(())?;
            }
            'r' => {}
            'n' => self.out.push(' '),
            _ => return None,
        }
        Some(())
    }
}

impl Value {
    fn finite(self) -> Option<Self> {
        self.num().is_finite().then_some(self)
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// An amount in whole points, sign dropped ("slows by 50%", not "-50%").
fn hundredths(h: i32) -> f64 {
    f64::from(h).abs() / 100.0
}

/// The effect's typical amount: the middle of its range.
fn points(e: &ClientSpellEffect) -> f64 {
    f64::midpoint(hundredths(e.min_hundredths), hundredths(e.max_hundredths))
}

/// Up to two decimals, trailing zeros dropped.
fn number(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

fn fixed(v: f64, decimals: u32) -> String {
    let d = usize::try_from(decimals).unwrap_or(0);
    let s = format!("{v:.d$}");
    if s.trim_start_matches('-')
        .chars()
        .all(|c| c == '0' || c == '.')
    {
        s.trim_start_matches('-').to_owned()
    } else {
        s
    }
}

/// `10 sec`, `1.5 sec`, `10 min`, `1 hour`, `2 days`: the largest unit that divides evenly.
fn duration(secs: f64) -> Option<String> {
    if secs <= 0.0 {
        return None;
    }
    let units = [
        (86_400.0, "day", "days"),
        (3_600.0, "hour", "hours"),
        (60.0, "min", "min"),
    ];
    for (size, one, many) in units {
        if secs >= size && near(secs % size, 0.0) {
            let n = secs / size;
            let unit = if near(n, 1.0) { one } else { many };
            return Some(format!("{} {unit}", number(n)));
        }
    }
    Some(format!("{} sec", number(secs)))
}

/// Evaluates `+ - * /` and parentheses over decimal numbers.
fn arithmetic(expr: &str) -> Option<f64> {
    let mut p = Arith {
        s: expr.chars().filter(|c| !c.is_whitespace()).collect(),
        pos: 0,
    };
    let v = p.sum()?;
    (p.pos == p.s.len() && v.is_finite()).then_some(v)
}

struct Arith {
    s: Vec<char>,
    pos: usize,
}

impl Arith {
    fn peek(&self) -> Option<char> {
        self.s.get(self.pos).copied()
    }

    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(op @ ('+' | '-')) = self.peek() {
            self.pos += 1;
            let r = self.product()?;
            v = if op == '+' { v + r } else { v - r };
        }
        Some(v)
    }

    fn product(&mut self) -> Option<f64> {
        let mut v = self.atom()?;
        while let Some(op @ ('*' | '/')) = self.peek() {
            self.pos += 1;
            let r = self.atom()?;
            if op == '/' && near(r, 0.0) {
                return None;
            }
            v = if op == '*' { v * r } else { v / r };
        }
        Some(v)
    }

    fn atom(&mut self) -> Option<f64> {
        match self.peek()? {
            '(' => {
                self.pos += 1;
                let v = self.sum()?;
                (self.peek()? == ')').then_some(())?;
                self.pos += 1;
                Some(v)
            }
            '-' => {
                self.pos += 1;
                Some(-self.atom()?)
            }
            _ => {
                let start = self.pos;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.pos += 1;
                }
                self.s
                    .get(start..self.pos)?
                    .iter()
                    .collect::<String>()
                    .parse()
                    .ok()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spell(id: u32, text: &str, duration_ms: Option<u32>, effects: &[(i32, u32)]) -> ClientSpell {
        ClientSpell {
            id: SpellId::new(id),
            description: text.to_owned(),
            duration_ms,
            effects: effects
                .iter()
                .zip(0..)
                .map(|(&(base, period_ms), index)| ClientSpellEffect {
                    index,
                    min_hundredths: base,
                    max_hundredths: base,
                    period_ms,
                    chain_targets: 0,
                })
                .collect(),
        }
    }

    fn describe(spells: Vec<ClientSpell>, id: u32) -> Option<String> {
        let spells: HashMap<SpellId, ClientSpell> = spells.into_iter().map(|s| (s.id, s)).collect();
        let names = HashMap::from([(SpellId::new(99), "Fireball".to_owned())]);
        Spellbook::new(&spells, &names).describe(SpellId::new(id))
    }

    fn one(text: &str, duration_ms: Option<u32>, effects: &[(i32, u32)]) -> Option<String> {
        describe(vec![spell(1, text, duration_ms, effects)], 1)
    }

    #[test]
    fn destiny_fills_points_and_duration() {
        assert_eq!(
            one(
                "Increases Strength by $s1 for $d.",
                Some(10_000),
                &[(20_000, 0)]
            )
            .as_deref(),
            Some("Increases Strength by 200 for 10 sec.")
        );
    }

    #[test]
    fn effect_index_and_m_and_negative_points() {
        assert_eq!(
            one(
                "Slows by $s2% and hits for $m1.",
                None,
                &[(5_000, 0), (-5_000, 0)]
            )
            .as_deref(),
            Some("Slows by 50% and hits for 50.")
        );
        assert_eq!(
            one("Hits for $s.", None, &[(700, 0)]).as_deref(),
            Some("Hits for 7.")
        );
        assert_eq!(
            one("Up by $s1%.", None, &[(250, 0)]).as_deref(),
            Some("Up by 2.5%.")
        );
    }

    #[test]
    fn ranges_show_both_ends_and_m_picks_one() {
        let mut s = spell(
            1,
            "Causes $s1 damage, at least $m1, at most $M1; $s2.",
            None,
            &[(0, 0), (500, 0)],
        );
        s.effects[0].min_hundredths = 27_300;
        s.effects[0].max_hundredths = 33_300;
        assert_eq!(
            describe(vec![s], 1).as_deref(),
            Some("Causes 273 to 333 damage, at least 273, at most 333; 5.")
        );
    }

    #[test]
    fn chain_targets() {
        let mut s = spell(
            1,
            "Affects $x1 targets, then $x2.",
            None,
            &[(100, 0), (100, 0)],
        );
        s.effects[0].chain_targets = 5;
        assert_eq!(
            describe(vec![s], 1).as_deref(),
            Some("Affects 5 targets, then 0.")
        );
    }

    #[test]
    fn over_time_and_tick_period() {
        assert_eq!(
            one(
                "Heals $o1 damage over $d, every $t1 sec.",
                Some(18_000),
                &[(10_000, 3_000)]
            )
            .as_deref(),
            Some("Heals 600 damage over 18 sec, every 3 sec.")
        );
    }

    #[test]
    fn durations_use_the_largest_whole_unit() {
        let d = |ms| one("for $d", Some(ms), &[]);
        assert_eq!(d(1_500).as_deref(), Some("for 1.5 sec"));
        assert_eq!(d(90_000).as_deref(), Some("for 90 sec"));
        assert_eq!(d(600_000).as_deref(), Some("for 10 min"));
        assert_eq!(d(3_600_000).as_deref(), Some("for 1 hour"));
        assert_eq!(d(7_200_000).as_deref(), Some("for 2 hours"));
        assert_eq!(d(86_400_000).as_deref(), Some("for 1 day"));
        assert_eq!(one("for $d", None, &[]), None);
    }

    #[test]
    fn other_spells_values_descriptions_and_names() {
        let spells = vec![
            spell(
                1,
                "Adds $2s1 Stamina for $2d. $@spelldesc3 Then $@spellname99.",
                None,
                &[],
            ),
            spell(2, "", Some(60_000), &[(1_000, 0)]),
            spell(3, "Shield for $s1.", None, &[(30_000, 0)]),
        ];
        assert_eq!(
            describe(spells, 1).as_deref(),
            Some("Adds 10 Stamina for 1 min. Shield for 300. Then Fireball.")
        );
    }

    #[test]
    fn expressions_division_and_plurals() {
        assert_eq!(
            one(
                "Restores ${($s1/5)*$d} mana over $d.",
                Some(30_000),
                &[(4_000, 0)]
            )
            .as_deref(),
            Some("Restores 240 mana over 30 sec.")
        );
        assert_eq!(
            one("Lasts ${$m1/60} minutes.", None, &[(300_000, 0)]).as_deref(),
            Some("Lasts 50 minutes.")
        );
        assert_eq!(
            one("Gain $/10;s1 rage.", None, &[(10_000, 0)]).as_deref(),
            Some("Gain 10 rage.")
        );
        assert_eq!(
            one("Removes $m1 poison $leffect:effects;.", None, &[(100, 0)]).as_deref(),
            Some("Removes 1 poison effect.")
        );
        assert_eq!(
            one("Removes $m1 $lcurse:curses;.", None, &[(200, 0)]).as_deref(),
            Some("Removes 2 curses.")
        );
    }

    #[test]
    fn colour_codes_are_dropped_and_lines_joined() {
        assert_eq!(
            one(
                "Imbue:\r\n\n|cFFFFD100Gold|r and |cnIQ1:plain|r.|nDone",
                None,
                &[]
            )
            .as_deref(),
            Some("Imbue: Gold and plain. Done")
        );
    }

    #[test]
    fn unsupported_or_broken_templates_give_none() {
        for text in [
            "Regen $?$PL<24[10][20] mana.",
            "Within $a1 yards.",
            "Stacks $u times.",
            "Broken ${$s1/0}.",
            "Open ${$s1",
            "Missing effect $s3.",
            "Unknown spell $5s1.",
            "Dangling $",
            "Pipe |Hlink|h",
            "",
            "   ",
        ] {
            assert_eq!(one(text, Some(1_000), &[(100, 0)]), None, "{text}");
        }
        assert_eq!(describe(vec![], 1), None);
    }

    #[test]
    fn self_referencing_descriptions_stop() {
        assert_eq!(one("Loop $@spelldesc1", None, &[]), None);
    }
}
