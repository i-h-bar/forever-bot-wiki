//! Fuzzy name matching that forgives slips onto neighbouring keys.
//!
//! Costs are in half-points: a likely slip costs 1, any other typo 2.

use std::collections::HashMap;
use std::iter::once;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::{EntityKind, EntityRef, NameQuery};

/// Most entities a [`Matches::Choice`] lists (Discord's limit for a menu).
pub const MAX_MATCHES: usize = 25;

/// A likely slip: neighbouring key, swap, doubled letter, or a space.
const SLIP: u8 = 1;
/// Any other wrong, missing or extra character.
const TYPO: u8 = 2;

/// Lowercases, drops accents and apostrophes, turns other punctuation into
/// single spaces, and drops a leading "the".
#[must_use]
pub fn prepare(s: &str) -> String {
    let plain: String = s
        .nfkd()
        .filter(|&c| !is_combining_mark(c) && !matches!(c, '\'' | '\u{2018}' | '\u{2019}'))
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    let joined = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    joined
        .strip_prefix("the ")
        .map(str::to_owned)
        .unwrap_or(joined)
}

/// The keys touching `key` on a QWERTY letter block.
const fn neighbours(key: u8) -> &'static [u8] {
    match key {
        b'q' => b"wa",
        b'w' => b"qeas",
        b'e' => b"wrsd",
        b'r' => b"etdf",
        b't' => b"ryfg",
        b'y' => b"tugh",
        b'u' => b"yihj",
        b'i' => b"uojk",
        b'o' => b"ipkl",
        b'p' => b"ol",
        b'a' => b"qwsz",
        b's' => b"weadzx",
        b'd' => b"ersfxc",
        b'f' => b"rtdgcv",
        b'g' => b"tyfhvb",
        b'h' => b"yugjbn",
        b'j' => b"uihknm",
        b'k' => b"iojlm",
        b'l' => b"opk",
        b'z' => b"asx",
        b'x' => b"sdzc",
        b'c' => b"dfxv",
        b'v' => b"fgcb",
        b'b' => b"ghvn",
        b'n' => b"hjbm",
        b'm' => b"jkn",
        _ => b"",
    }
}

/// One bit per letter or digit; 0 for anything else.
const fn bit(c: u8) -> u64 {
    match c {
        b'a'..=b'z' => 1 << (c - b'a'),
        b'0'..=b'9' => 1 << (c - b'0' + 26),
        _ => 0,
    }
}

/// The set of letters and digits in `s`.
const fn letters(mut s: &[u8]) -> u64 {
    let mut set = 0;
    while let [c, rest @ ..] = s {
        set |= bit(*c);
        s = rest;
    }
    set
}

/// [`neighbours`] of each letter as a set, in [`bit`] order. Digits have none.
const NEIGHBOURS: [u64; 26] = {
    let mut sets = [0; 26];
    let mut rest: &mut [u64] = &mut sets;
    let mut key = b'a';
    while let [set, more @ ..] = rest {
        *set = letters(neighbours(key));
        key += 1;
        rest = more;
    }
    sets
};

#[cfg(test)]
const fn near(a: u8, b: u8) -> bool {
    letters(neighbours(a)) & bit(b) != 0
}

/// The most a query of `len` characters may differ from a name.
const fn limit(len: usize) -> u8 {
    match len {
        0..=3 => 0,
        4..=8 => 2,
        9..=12 => 3,
        _ => 4,
    }
}

/// Cost of adding or removing `c` after `previous`.
const fn step_cost(previous: Option<u8>, c: u8) -> u8 {
    match previous {
        _ if c == b' ' => SLIP,
        Some(p) if p == c => SLIP,
        _ => TYPO,
    }
}

/// One query character with what comparing it needs.
struct Key {
    c: u8,
    /// The keys around it, as [`bit`]s.
    close: u64,
    /// Cost of leaving it out.
    remove: u8,
}

fn keys(query: &[u8]) -> Vec<Key> {
    let previous = once(None).chain(query.iter().copied().map(Some));
    query
        .iter()
        .zip(previous)
        .map(|(&c, p)| Key {
            c,
            close: letters(neighbours(c)),
            remove: step_cost(p, c),
        })
        .collect()
}

/// Three rows of costs, reused between comparisons.
#[derive(Default)]
struct Rows {
    before: Vec<u8>,
    above: Vec<u8>,
    row: Vec<u8>,
}

/// More than any limit: a cell outside the band.
const FAR: u8 = u8::MAX;

/// How far `query` is from `name`, or `None` when that is above `limit`.
///
/// An edit distance (optimal string alignment) with the costs above. Each
/// extra or missing character costs at least 1, so only cells within `limit`
/// of the diagonal can matter; the rest stay [`FAR`].
fn cost(query: &[Key], name: &[u8], limit: u8, rows: &mut Rows) -> Option<u8> {
    let Rows { before, above, row } = rows;
    let reach = usize::from(limit);
    for r in [&mut *before, &mut *above, &mut *row] {
        r.clear();
        r.resize(name.len() + 1, FAR);
    }
    let mut total = 0u8;
    let mut previous = None;
    *above.first_mut()? = 0;
    for (cell, &n) in above.iter_mut().skip(1).zip(name) {
        total = total.saturating_add(step_cost(previous, n));
        *cell = total;
        previous = Some(n);
    }

    let mut previous_q = None;
    let mut previous_lowest = 0u8;
    for (i, key) in query.iter().enumerate() {
        // Columns `start..=end` of this row, where column `c` ends at `name[c - 1]`.
        let start = (i + 1).saturating_sub(reach).max(1);
        let end = (i + 1 + reach).min(name.len());
        let mut left = if i < reach {
            above.first()?.saturating_add(key.remove)
        } else {
            FAR
        };
        *row.first_mut()? = left;
        let mut lowest = left;
        let mut previous_n = start.checked_sub(2).and_then(|c| name.get(c)).copied();
        let cells = row.get_mut(start..=end)?;
        let pairs = above.get(start - 1..=end)?.windows(2);
        let no_swap = (start == 1).then_some(&FAR);
        let swaps = no_swap
            .into_iter()
            .chain(before.get(start.saturating_sub(2)..)?);
        for (((cell, &n), pair), &swap) in cells
            .iter_mut()
            .zip(name.get(start - 1..end)?)
            .zip(pairs)
            .zip(swaps)
        {
            let &[diagonal, up] = pair else { continue };
            let change = if key.c == n {
                0
            } else if key.close & bit(n) != 0 {
                SLIP
            } else {
                TYPO
            };
            let mut best = diagonal
                .saturating_add(change)
                .min(up.saturating_add(key.remove))
                .min(left.saturating_add(step_cost(previous_n, n)));
            if previous_n == Some(key.c) && previous_q == Some(n) {
                best = best.min(swap.saturating_add(SLIP));
            }
            *cell = best;
            lowest = lowest.min(best);
            left = best;
            previous_n = Some(n);
        }
        if let Some(beyond) = row.get_mut(end + 1) {
            *beyond = FAR;
        }
        // A swap reaches back over a row, so one dear row alone proves nothing.
        if lowest > limit && previous_lowest.saturating_add(SLIP) > limit {
            return None;
        }
        previous_lowest = lowest;
        previous_q = Some(key.c);
        std::mem::swap(before, above);
        std::mem::swap(above, row);
    }
    above.last().copied().filter(|&c| c <= limit)
}

/// Whether a raw name looks like developer leftovers. Case matters: `OLD`
/// marks junk, but real names start with `Old `.
fn is_junk(kind: EntityKind, name: &str) -> bool {
    let item_prefix = ["Test ", "QA", "OLD", "Monster - "]
        .iter()
        .any(|p| name.starts_with(p));
    (kind == EntityKind::Item && item_prefix)
        || name.contains("(test)")
        || name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| w == "DNT")
}

/// What a search found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Matches {
    /// Nothing close enough, or far too much.
    Nothing,
    /// One entity, with confidence.
    One(EntityRef),
    /// Entities to choose between, best first.
    Choice {
        /// At most [`MAX_MATCHES`].
        entities: Vec<EntityRef>,
        /// How many matched in all.
        total: usize,
    },
}

#[derive(Debug)]
struct Word {
    start: usize,
    end: usize,
    letters: u64,
}

/// One prepared name and the entities sharing it.
#[derive(Debug)]
struct Name {
    text: String,
    letters: u64,
    words: Vec<Word>,
    entities: Vec<Named>,
}

#[derive(Debug, Clone, Copy)]
struct Named {
    entity: EntityRef,
    junk: bool,
}

impl Name {
    fn new(text: String) -> Self {
        let mut words = Vec::new();
        let mut start = 0;
        for w in text.split(' ') {
            let end = start + w.len();
            words.push(Word {
                start,
                end,
                letters: letters(w.as_bytes()),
            });
            start = end + 1;
        }
        Self {
            letters: letters(text.as_bytes()),
            text,
            words,
            entities: Vec::new(),
        }
    }
}

/// The steps of a search, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Exact,
    Typo,
    Part,
    PartTypo,
}

/// A prepared query with what each comparison needs.
struct Needle {
    keys: Vec<Key>,
    letters: u64,
    words: usize,
    limit: u8,
    filter: bool,
    rows: Rows,
}

impl Needle {
    /// Whether the distinct letters of `a` missing from `b` already cost more
    /// than the limit. Each costs a [`SLIP`] at least, and a [`TYPO`] when
    /// `b` has none of the keys around it.
    fn too_many_missing(&self, a: u64, b: u64) -> bool {
        let limit = u32::from(self.limit);
        let mut missing = a & !b;
        if missing.count_ones() > limit {
            return true;
        }
        let mut least = 0;
        while missing != 0 {
            let lone = missing.trailing_zeros();
            let close = NEIGHBOURS.get(lone as usize).copied().unwrap_or(0);
            least += u32::from(if close & b == 0 { TYPO } else { SLIP });
            missing &= missing - 1;
        }
        least > limit
    }

    fn cost(&mut self, text: &[u8], letters: u64) -> Option<u8> {
        if self.filter
            && (text.len().abs_diff(self.keys.len()) > usize::from(self.limit)
                || self.too_many_missing(self.letters, letters)
                || self.too_many_missing(letters, self.letters))
        {
            return None;
        }
        cost(&self.keys, text, self.limit, &mut self.rows)
    }

    fn compare(&mut self, name: &Name) -> Option<(Step, u8)> {
        if self.filter && self.too_many_missing(self.letters, name.letters) {
            return None;
        }
        let text = name.text.as_bytes();
        if let Some(c) = self.cost(text, name.letters) {
            return Some((if c == 0 { Step::Exact } else { Step::Typo }, c));
        }
        let sizes = self.words.saturating_sub(1).max(1)..=self.words + 1;
        let best = sizes
            .filter(|&size| size < name.words.len())
            .flat_map(|size| name.words.windows(size))
            .filter_map(|run| {
                let part = text.get(run.first()?.start..run.last()?.end)?;
                self.cost(part, run.iter().fold(0, |set, w| set | w.letters))
            })
            .min()?;
        Some((
            if best == 0 {
                Step::Part
            } else {
                Step::PartTypo
            },
            best,
        ))
    }
}

/// Every searchable name, held in memory.
#[derive(Debug, Default)]
pub struct NameIndex {
    names: HashMap<EntityKind, Vec<Name>>,
    len: usize,
}

impl NameIndex {
    /// Prepares `names` for searching. Names with no letters or digits are left out.
    #[must_use]
    pub fn new(names: impl IntoIterator<Item = (EntityRef, String)>) -> Self {
        let mut grouped: HashMap<(EntityKind, String), Vec<Named>> = HashMap::new();
        let mut len = 0;
        for (entity, raw) in names {
            let text = prepare(&raw);
            if text.is_empty() {
                continue;
            }
            len += 1;
            let junk = is_junk(entity.kind(), &raw);
            grouped
                .entry((entity.kind(), text))
                .or_default()
                .push(Named { entity, junk });
        }
        let mut names: HashMap<EntityKind, Vec<Name>> = HashMap::new();
        for ((kind, text), entities) in grouped {
            names.entry(kind).or_default().push(Name {
                entities,
                ..Name::new(text)
            });
        }
        Self { names, len }
    }

    /// How many entities are held.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether nothing is held.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The best matches for `q`: items and quests unless it names a kind.
    #[must_use]
    pub fn search(&self, q: &NameQuery) -> Matches {
        self.run(q, true)
    }

    /// `filter` skips names that cannot match before scoring them; it only
    /// changes the speed.
    fn run(&self, q: &NameQuery, filter: bool) -> Matches {
        let text = q.text().as_bytes();
        let mut needle = Needle {
            keys: keys(text),
            letters: letters(text),
            words: q.text().split(' ').count(),
            limit: limit(text.len()),
            filter,
            rows: Rows::default(),
        };
        let only = q.kind().map(|k| [k]);
        let kinds = only
            .as_ref()
            .map_or(&[EntityKind::Item, EntityKind::Quest][..], |k| &k[..]);

        // Costs are whole half-points, so "under half a point above the best"
        // means equal to the best. Earlier kinds win ties.
        let mut best: Option<(Step, u8)> = None;
        let mut hits: Vec<&Name> = Vec::new();
        for kind in kinds {
            let mut best_here = None;
            let mut hits_here = Vec::new();
            for name in self.names.get(kind).into_iter().flatten() {
                let Some(score) = needle.compare(name) else {
                    continue;
                };
                if best_here.is_none_or(|b| score < b) {
                    best_here = Some(score);
                    hits_here.clear();
                }
                if best_here == Some(score) {
                    hits_here.push(name);
                }
            }
            if let Some(here) = best_here
                && best.is_none_or(|b| here < b)
            {
                best = best_here;
                hits = hits_here;
            }
        }
        best.map_or(Matches::Nothing, |(step, _)| conclude(step, &hits))
    }
}

/// Turns the best hits into what the bot should do with them.
fn conclude(step: Step, hits: &[&Name]) -> Matches {
    let mut named: Vec<(usize, Named)> = hits
        .iter()
        .flat_map(|n| n.entities.iter().map(|&e| (n.text.len(), e)))
        .collect();
    if named.iter().any(|(_, n)| !n.junk) {
        named.retain(|(_, n)| !n.junk);
    }
    named.sort_by_key(|(len, n)| (*len, n.entity));
    let total = named.len();
    match named.as_slice() {
        [] => Matches::Nothing,
        [(_, only)] if step != Step::PartTypo => Matches::One(only.entity),
        _ if total > MAX_MATCHES && step >= Step::Part => Matches::Nothing,
        all => Matches::Choice {
            entities: all
                .iter()
                .take(MAX_MATCHES)
                .map(|(_, n)| n.entity)
                .collect(),
            total,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::{EntityKind, EntityRef, NameQuery};
    use EntityKind::{Item, Npc, Quest};

    #[test]
    fn prepare_levels_out_case_accents_and_punctuation() {
        for (raw, want) in [
            ("Smite's  Mighty Hammer", "smites mighty hammer"),
            ("Smite\u{2019}s Mighty Hammer", "smites mighty hammer"),
            ("The Defias Brotherhood", "defias brotherhood"),
            ("Plans: Arcanite Reaper", "plans arcanite reaper"),
            ("Crüel Bärb", "cruel barb"),
            ("The", "the"),
        ] {
            assert_eq!(prepare(raw), want);
        }
    }

    #[test]
    fn queries_need_some_text_but_not_too_much() {
        assert!(NameQuery::new("🔥 !!", None).is_none());
        assert!(NameQuery::new(&"a".repeat(80), None).is_some());
        assert!(NameQuery::new(&"a".repeat(81), None).is_none());
    }

    fn cost_of(query: &str, name: &str, limit: u8) -> Option<u8> {
        let mut rows = Rows::default();
        cost(&keys(query.as_bytes()), name.as_bytes(), limit, &mut rows)
    }

    /// `cost` with no shortcuts: slower and simpler, to check it against.
    fn reference(query: &[u8], name: &[u8], limit: u8) -> Option<u8> {
        let mut before: Vec<u8> = Vec::with_capacity(name.len() + 1);
        let mut above: Vec<u8> = Vec::with_capacity(name.len() + 1);
        let mut row: Vec<u8> = Vec::with_capacity(name.len() + 1);
        let mut total = 0u8;
        above.push(total);
        let mut previous = None;
        for &n in name {
            total = total.saturating_add(step_cost(previous, n));
            above.push(total);
            previous = Some(n);
        }

        let mut previous_q = None;
        for &q in query {
            let remove = step_cost(previous_q, q);
            let close = letters(neighbours(q));
            let mut left = above.first()?.saturating_add(remove);
            row.clear();
            row.push(left);
            let mut previous_n = None;
            let swaps = once(None).chain(before.iter().copied().map(Some));
            for ((&n, pair), swap) in name
                .iter()
                .zip(above.windows(2))
                .zip(swaps.chain(std::iter::repeat(None)))
            {
                let &[diagonal, up] = pair else { continue };
                let change = if q == n {
                    0
                } else if close & bit(n) != 0 {
                    SLIP
                } else {
                    TYPO
                };
                let mut best = diagonal
                    .saturating_add(change)
                    .min(up.saturating_add(remove))
                    .min(left.saturating_add(step_cost(previous_n, n)));
                if let Some(swap) = swap
                    && previous_n == Some(q)
                    && previous_q == Some(n)
                {
                    best = best.min(swap.saturating_add(SLIP));
                }
                row.push(best);
                left = best;
                previous_n = Some(n);
            }
            previous_q = Some(q);
            std::mem::swap(&mut before, &mut above);
            std::mem::swap(&mut above, &mut row);
        }
        above.last().copied().filter(|&c| c <= limit)
    }

    #[test]
    fn shortcuts_never_change_a_cost_after_two_typos() {
        for name in ["destiny", "cutlass", "krol blade", "hogger", "cruel barb"] {
            for once in typos(name) {
                for twice in typos(&once) {
                    for limit in 0..=4 {
                        assert_eq!(
                            cost_of(&twice, name, limit),
                            reference(twice.as_bytes(), name.as_bytes(), limit),
                            "{twice} -> {name} within {limit}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_slip_and_a_swap_are_both_forgiven() {
        assert_eq!(cost_of("fetsiny", "destiny", 2), Some(2));
    }

    #[test]
    fn the_band_never_changes_a_cost() {
        let names: BTreeSet<String> = fixture().iter().map(|(_, n)| prepare(n)).collect();
        for name in names.iter().take(20) {
            for typo in typos(name) {
                for other in &names {
                    for limit in 0..=4 {
                        assert_eq!(
                            cost_of(&typo, other, limit),
                            reference(typo.as_bytes(), other.as_bytes(), limit),
                            "{typo} -> {other} within {limit}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn typo_costs_in_half_points() {
        for (q, n, want) in [
            ("bsrb", "barb", 1),
            ("cloht", "cloth", 1),
            ("hoger", "hogger", 1),
            ("hoggger", "hogger", 1),
            ("cruelbarb", "cruel barb", 1),
            ("cru el", "cruel", 1),
            ("crual", "cruel", 2),
            ("barbs", "barb", 2),
            ("brb", "barb", 2),
            ("barb", "barb", 0),
        ] {
            assert_eq!(cost_of(q, n, 8), Some(want), "{q} -> {n}");
        }
        assert_eq!(cost_of("crual", "cruel", 1), None);
        assert_eq!([3, 4, 8, 9, 12, 13].map(limit), [0, 2, 2, 3, 3, 4]);
    }

    #[test]
    fn neighbours_are_symmetric_and_pinned() {
        let near_to = |a: u8| -> String {
            (b'a'..=b'z')
                .filter(|&b| near(a, b))
                .map(char::from)
                .collect()
        };
        for (key, want) in [
            (b's', "adewxz"),
            (b'g', "bfhtvy"),
            (b'a', "qswz"),
            (b'b', "ghnv"),
            (b'p', "lo"),
        ] {
            assert_eq!(near_to(key), want, "{}", char::from(key));
        }
        for a in b'a'..=b'z' {
            assert!(!near(a, a));
            for b in b'a'..=b'z' {
                assert_eq!(near(a, b), near(b, a));
            }
        }
        assert!((b'0'..=b'9').all(|d| (b'a'..=b'z').all(|c| !near(d, c) && !near(c, d))));
    }

    const NAMES: &[(EntityKind, u32, &str)] = &[
        (Item, 1, "Cruel Barb"),
        (Item, 2, "Krol Blade"),
        (Item, 3, "Linen Cloth"),
        (Item, 4, "Bolt of Linen Cloth"),
        (Item, 5, "Hearthstone"),
        (Item, 6, "Scarlet Hearthstone"),
        (Item, 7, "Ashkandi, Greatsword of the Brotherhood"),
        (Item, 8, "Thunderfury, Blessed Blade of the Windseeker"),
        (Item, 9, "Thunderfury, Blessed Blade of the Windseeker"),
        (Item, 10, "Wall of Water"),
        (Item, 11, "Report on The Defias Brotherhood"),
        (Item, 12, "Deadmines Cleaver"),
        (Item, 13, "Arcanite Reaper"),
        (Item, 14, "Monster - Axe, 2H Arcanite Reaper"),
        (Item, 15, "Old Skull"),
        (Item, 16, "OLDThick Shirt"),
        (Quest, 1, "Call of Water"),
        (Quest, 2, "Call of Water"),
        (Quest, 3, "Call of Water"),
        (Quest, 4, "The Defias Brotherhood"),
        (Quest, 5, "The Defias Brotherhood"),
        (Quest, 6, "The Defias Brotherhood"),
        (Quest, 7, "Deadmire"),
        (Npc, 1, "Fandral Staghelm"),
        (Npc, 2, "Melithar Staghelm"),
        (Npc, 3, "Arch Druid Fandral Staghelm"),
        (Npc, 4, "Hogger"),
        (Npc, 5, "Edwin VanCleef"),
        (Npc, 6, "(DNT) Hogger Bunny"),
    ];

    fn fixture() -> Vec<(EntityRef, String)> {
        let mut all: Vec<(EntityRef, String)> = NAMES
            .iter()
            .map(|&(k, id, n)| (EntityRef::new(k, id), n.to_owned()))
            .collect();
        all.extend((100..150).map(|id| {
            (
                EntityRef::new(Item, id),
                "Signet Ring of the Bronze Dragonflight".to_owned(),
            )
        }));
        all.extend((0..30u8).map(|i| {
            let (a, b) = (char::from(b'A' + i % 26), char::from(b'a' + i / 26));
            (
                EntityRef::new(Item, 200 + u32::from(i)),
                format!("{a}{b} Sword"),
            )
        }));
        all
    }

    fn query(q: &str) -> NameQuery {
        match q.split_once(':') {
            Some((k, name)) => NameQuery::new(name, EntityKind::parse(k)).unwrap(),
            None => NameQuery::new(q, None).unwrap(),
        }
    }

    fn found(index: &NameIndex, q: &str) -> (Vec<String>, usize, bool) {
        match index.search(&query(q)) {
            Matches::Nothing => (vec![], 0, false),
            Matches::One(e) => (vec![e.to_string()], 1, false),
            Matches::Choice { entities, total } => (
                entities.iter().map(ToString::to_string).collect(),
                total,
                true,
            ),
        }
    }

    #[test]
    fn catalog_examples() {
        let index = NameIndex::new(fixture());
        assert_eq!(index.len(), NAMES.len() + 80);
        for (q, want) in [
            ("cruel barb", "item:1"),
            ("crual barb", "item:1"),
            ("cruel bsrb", "item:1"),
            ("cruelbarb", "item:1"),
            ("krol blafe", "item:2"),
            ("linen cloht", "item:3"),
            ("heartstone", "item:5"),
            ("ashkandi", "item:7"),
            ("deadmines", "item:12"),
            ("arcanite reaper", "item:13"),
            ("reaper", "item:13"),
            ("old skull", "item:15"),
            ("oldthick shirt", "item:16"),
            ("npc:hoger", "npc:4"),
            ("npc:hogger", "npc:4"),
            ("npc:vancleef", "npc:5"),
            ("item:call of water", "item:10"),
        ] {
            assert_eq!(found(&index, q), (vec![want.into()], 1, false), "{q}");
        }
        for (q, want) in [
            ("thunderfury", &["item:8", "item:9"][..]),
            ("tunderfurry", &["item:8", "item:9"]),
            ("call of water", &["quest:1", "quest:2", "quest:3"]),
            ("call of watwr", &["quest:1", "quest:2", "quest:3"]),
            ("defias brotherhood", &["quest:4", "quest:5", "quest:6"]),
            ("npc:staghelm", &["npc:1", "npc:2", "npc:3"]),
            ("npc:stagelm", &["npc:1", "npc:2", "npc:3"]),
            ("npc:vabcleef", &["npc:5"]),
        ] {
            let want: Vec<String> = want.iter().map(ToString::to_string).collect();
            let n = want.len();
            assert_eq!(found(&index, q), (want, n, true), "{q}");
        }
        for q in ["sword", "lol what", "hogger"] {
            assert_eq!(found(&index, q), (vec![], 0, false), "{q}");
        }
        let rings: Vec<String> = (100..125).map(|id| format!("item:{id}")).collect();
        assert_eq!(
            found(&index, "signet ring of the bronze dragonflight"),
            (rings, 50, true)
        );
    }

    /// Every one-character deletion, doubling, swap and replacement of `s`.
    fn typos(s: &str) -> BTreeSet<String> {
        let chars: Vec<char> = s.chars().collect();
        let mut out = BTreeSet::new();
        for i in 0..chars.len() {
            let mut add = |f: &dyn Fn(&mut Vec<char>)| {
                let mut c = chars.clone();
                f(&mut c);
                out.insert(c.into_iter().collect::<String>());
            };
            add(&|c| {
                c.remove(i);
            });
            add(&|c| c.insert(i, c[i]));
            add(&|c| c[i] = 's');
            add(&|c| {
                if i > 0 {
                    c.swap(i - 1, i);
                }
            });
        }
        out
    }

    #[test]
    fn the_filter_never_changes_a_result_after_two_typos() {
        let index = NameIndex::new(fixture());
        for (name, kind) in [("cruel barb", None), ("staghelm", Some(Npc))] {
            for once in typos(name) {
                for twice in typos(&once) {
                    let q = NameQuery::new(&twice, kind).unwrap();
                    assert_eq!(index.run(&q, true), index.run(&q, false), "{twice}");
                }
            }
        }
    }

    #[test]
    fn the_filter_never_changes_a_result() {
        let index = NameIndex::new(fixture());
        let names: BTreeSet<(EntityKind, String)> =
            fixture().into_iter().map(|(e, n)| (e.kind(), n)).collect();
        for (kind, name) in names {
            for typo in typos(&name) {
                for k in [None, Some(kind)] {
                    let Some(q) = NameQuery::new(&typo, k) else {
                        continue;
                    };
                    assert_eq!(index.run(&q, true), index.run(&q, false), "{typo} {k:?}");
                }
            }
        }
    }
}
