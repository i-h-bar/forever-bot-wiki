//! The Wowhead link trigger: `https://www.wowhead.com/forever/<kind>=<id>`.

use crate::lookup::{EntityKind, EntityRef, Found, Lookup, LookupExtractor, parse_id};

/// URL kinds the bot expands; anything else is ignored.
const KINDS: [(&str, EntityKind); 4] = [
    ("item", EntityKind::Item),
    ("quest", EntityKind::Quest),
    ("npc", EntityKind::Npc),
    ("object", EntityKind::Object),
];
const HOSTS: [&str; 2] = ["wowhead.com", "www.wowhead.com"];
const SCHEMES: [&str; 2] = ["https://", "http://"];
const FLAVOUR: &str = "forever";

/// Finds Wowhead Forever links for items, quests, NPCs and objects.
#[derive(Debug, Clone, Copy, Default)]
pub struct WowheadLinkExtractor;

impl LookupExtractor for WowheadLinkExtractor {
    fn extract(&self, text: &str) -> Vec<Found> {
        let lower = text.to_ascii_lowercase();
        let mut found = Vec::new();
        let mut from = 0;
        while let Some(pos) = lower.get(from..).and_then(|rest| rest.find("http")) {
            let start = from + pos;
            if let Some(entity) = lower.get(start..).and_then(parse_link) {
                found.push(Found {
                    offset: start,
                    lookup: Lookup::Exact(entity),
                });
            }
            from = start + 1;
        }
        found
    }
}

const fn is_stop(c: char) -> bool {
    c.is_ascii_whitespace()
        || matches!(
            c,
            '?' | '#' | '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | '|'
        )
}

/// Parses one lowercase link at the start of `s`.
fn parse_link(s: &str) -> Option<EntityRef> {
    let rest = SCHEMES.iter().find_map(|scheme| s.strip_prefix(scheme))?;
    let end = rest
        .find(|c: char| c.is_whitespace() || is_stop(c))
        .unwrap_or(rest.len());
    let url = rest.get(..end)?;
    let (host, path) = url.split_once('/')?;
    if !HOSTS.contains(&host) {
        return None;
    }
    let mut segments = path.split('/');
    if segments.next()? != FLAVOUR {
        return None;
    }
    let mut seg = segments.next()?;
    if seg.len() == 2 && seg.bytes().all(|b| b.is_ascii_alphabetic()) {
        seg = segments.next()?;
    }
    let (kind, value) = seg.split_once('=')?;
    let kind = KINDS.iter().find(|(k, _)| *k == kind)?.1;
    let digits = value
        .find(|c: char| !c.is_ascii_digit())
        .map_or(value, |n| value.get(..n).unwrap_or(""));
    Some(EntityRef::new(kind, parse_id(digits)?))
}

/// The Wowhead Forever page for an entity.
#[must_use]
pub fn wowhead_url(entity: EntityRef) -> String {
    format!(
        "https://www.wowhead.com/{FLAVOUR}/{}={}",
        entity.kind().as_str(),
        entity.id()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NpcId;
    use crate::lookup::{EntityRef, Lookup, LookupExtractor};

    fn ids(text: &str) -> Vec<String> {
        WowheadLinkExtractor
            .extract(text)
            .into_iter()
            .map(|f| match f.lookup {
                Lookup::Exact(e) => e.to_string(),
                Lookup::Search(q) => panic!("unexpected search {q:?}"),
            })
            .collect()
    }

    #[test]
    fn wowhead_link_table() {
        let cases: &[(&str, &[&str])] = &[
            (
                "https://www.wowhead.com/forever/item=19019/thunderfury-blessed-blade",
                &["item:19019"],
            ),
            ("https://www.wowhead.com/forever/quest=2", &["quest:2"]),
            (
                "https://wowhead.com/forever/npc=639/edwin-vancleef",
                &["npc:639"],
            ),
            (
                "http://www.wowhead.com/forever/object=1617",
                &["object:1617"],
            ),
            (
                "https://www.wowhead.com/forever/de/item=19019",
                &["item:19019"],
            ),
            ("HTTPS://WWW.WOWHEAD.COM/Forever/ITEM=647", &["item:647"]),
            (
                "https://www.wowhead.com/forever/item=647?xyz=1#comments",
                &["item:647"],
            ),
            (
                "look (https://www.wowhead.com/forever/item=647).",
                &["item:647"],
            ),
            (
                "[Destiny](https://www.wowhead.com/forever/item=647)",
                &["item:647"],
            ),
            ("https://www.wowhead.com/classic/item=647", &[]),
            ("https://www.wowhead.com/item=647", &[]),
            ("https://www.wowhead.com/forever/spell=133", &[]),
            ("https://www.wowhead.com/forever/item=0", &[]),
            ("https://www.wowhead.com/forever/item=4294967296", &[]),
            ("https://www.wowhead.com/forever/item=", &[]),
            ("<https://www.wowhead.com/forever/item=647>", &["item:647"]),
            (
                "https://www.wowhead.com/forever/quest=214/red-silk-bandanas",
                &["quest:214"],
            ),
            (
                "https://www.wowhead.com/forever/item=6622/sword-of-zeal",
                &["item:6622"],
            ),
            (
                "https://www.wowhead.com/forever/npc=15742/colossus-of-ashi",
                &["npc:15742"],
            ),
            ("https://www.wowhead.com/forever/zone=440/tanaris", &[]),
            ("https://evilwowhead.com/forever/item=647", &[]),
            ("https://www.wowhead.com.evil/forever/item=647", &[]),
            ("www.wowhead.com/forever/item=647", &[]),
            (
                "a https://www.wowhead.com/forever/npc=1 b https://www.wowhead.com/forever/item=2",
                &["npc:1", "item:2"],
            ),
        ];
        for (text, want) in cases {
            assert_eq!(ids(text), *want, "{text}");
        }
    }

    #[test]
    fn offsets_point_at_the_link() {
        let found = WowheadLinkExtractor.extract("hi https://www.wowhead.com/forever/item=1");
        assert_eq!(found[0].offset, 3);
    }

    #[test]
    fn wowhead_urls_are_canonical() {
        assert_eq!(
            wowhead_url(EntityRef::Npc(NpcId::new(639))),
            "https://www.wowhead.com/forever/npc=639"
        );
    }
}
