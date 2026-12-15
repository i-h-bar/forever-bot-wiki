//! The `[[name]]` trigger, with an optional kind: `[[npc:Staghelm]]`.

use crate::lookup::{EntityKind, Found, Lookup, LookupExtractor, NameQuery};

const OPEN: &str = "[[";
const CLOSE: &str = "]]";

/// Finds names in double square brackets.
#[derive(Debug, Clone, Copy, Default)]
pub struct BracketNameExtractor;

impl LookupExtractor for BracketNameExtractor {
    fn extract(&self, text: &str) -> Vec<Found> {
        let mut found = Vec::new();
        let mut from = 0;
        while let Some(pos) = text.get(from..).and_then(|rest| rest.find(OPEN)) {
            let offset = from + pos;
            let inner = text
                .get(offset + OPEN.len()..)
                .and_then(|rest| rest.split_once(CLOSE))
                .filter(|(inner, after)| is_name(inner) && !after.starts_with('('))
                .map(|(inner, _)| inner);
            let Some(inner) = inner else {
                from = offset + 1;
                continue;
            };
            if let Some(query) = parse(inner) {
                found.push(Found {
                    offset,
                    lookup: Lookup::Search(query),
                });
            }
            from = offset + OPEN.len() + inner.len() + CLOSE.len();
        }
        found
    }
}

/// Links and nested or broken brackets are not names.
fn is_name(inner: &str) -> bool {
    !inner.contains(['[', ']', '\n', '\r']) && !inner.contains("://")
}

/// Splits off a known kind; any other word before a colon is part of the name.
fn parse(inner: &str) -> Option<NameQuery> {
    let prefixed = inner.split_once(':').and_then(|(kind, name)| {
        EntityKind::parse(&kind.trim().to_ascii_lowercase()).map(|kind| (kind, name))
    });
    match prefixed {
        Some((kind, name)) => NameQuery::new(name.trim(), Some(kind)),
        None => NameQuery::new(inner.trim(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strip_code;

    fn found(text: &str) -> Vec<(usize, String)> {
        BracketNameExtractor
            .extract(text)
            .into_iter()
            .map(|f| match f.lookup {
                Lookup::Search(q) => (
                    f.offset,
                    q.kind().map_or_else(
                        || q.text().to_owned(),
                        |k| format!("{}:{}", k.as_str(), q.text()),
                    ),
                ),
                Lookup::Exact(e) => panic!("unexpected {e}"),
            })
            .collect()
    }

    fn names(text: &str) -> Vec<String> {
        found(text).into_iter().map(|(_, n)| n).collect()
    }

    #[test]
    fn offsets_point_at_the_brackets() {
        assert_eq!(
            found("I just got the cool sword [[crual barb]] from the deadmines"),
            [(26, "crual barb".to_owned())]
        );
    }

    #[test]
    fn bracket_table() {
        let cases: &[(&str, &[&str])] = &[
            ("[[npc:Staghelm]]", &["npc:staghelm"]),
            ("[[ NPC : Staghelm ]]", &["npc:staghelm"]),
            (
                "[[quest:x y]] [[object:z]] [[item:w]]",
                &["quest:x y", "object:z", "item:w"],
            ),
            ("[[Plans: Arcanite Reaper]]", &["plans arcanite reaper"]),
            ("[[[cruel barb]]]", &["cruel barb"]),
            ("[[a [[cruel barb]]", &["cruel barb"]),
            ("é[[cruel barb]]é", &["cruel barb"]),
            ("[[]]", &[]),
            ("[[npc:]]", &[]),
            ("[[ ]]", &[]),
            ("[[cruel barb]", &[]),
            ("[cruel barb]", &[]),
            ("[[a\nb]]", &[]),
            ("[[cruel barb](http://x)]", &[]),
            ("[[cruel barb]](http://x)", &[]),
            ("[[https://www.wowhead.com/forever/item=647]]", &[]),
        ];
        for (text, want) in cases {
            assert_eq!(names(text), *want, "{text}");
        }
    }

    #[test]
    fn walls_of_brackets_find_nothing() {
        assert_eq!(names(&"[".repeat(2000)), [""; 0]);
        assert_eq!(names(&("[[".repeat(500) + &"]]".repeat(500))), [""; 0]);
    }

    #[test]
    fn code_and_spoilers_are_ignored() {
        assert_eq!(names(&strip_code("`[[a b]]` ||[[a b]]||")), [""; 0]);
    }
}
