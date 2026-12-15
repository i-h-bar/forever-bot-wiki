//! What a trigger asks for, and the shared pre-processing of message text.

use std::fmt;

use crate::{ItemId, NpcId, ObjectId, QuestId, prepare};

/// The kinds of entity a lookup can name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EntityKind {
    /// An item.
    Item,
    /// A quest.
    Quest,
    /// A non-player character.
    Npc,
    /// A game object.
    Object,
}

impl EntityKind {
    /// Every kind.
    pub const ALL: [Self; 4] = [Self::Item, Self::Quest, Self::Npc, Self::Object];

    /// Lowercase name, as in URLs and component IDs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Item => "item",
            Self::Quest => "quest",
            Self::Npc => "npc",
            Self::Object => "object",
        }
    }

    /// The inverse of [`Self::as_str`]; exact lowercase only.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// One entity, by kind and ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EntityRef {
    /// An item.
    Item(ItemId),
    /// A quest.
    Quest(QuestId),
    /// A non-player character.
    Npc(NpcId),
    /// A game object.
    Object(ObjectId),
}

impl EntityRef {
    /// Builds a reference from a kind and a raw ID.
    #[must_use]
    pub const fn new(kind: EntityKind, id: u32) -> Self {
        match kind {
            EntityKind::Item => Self::Item(ItemId::new(id)),
            EntityKind::Quest => Self::Quest(QuestId::new(id)),
            EntityKind::Npc => Self::Npc(NpcId::new(id)),
            EntityKind::Object => Self::Object(ObjectId::new(id)),
        }
    }

    /// The kind.
    #[must_use]
    pub const fn kind(self) -> EntityKind {
        match self {
            Self::Item(_) => EntityKind::Item,
            Self::Quest(_) => EntityKind::Quest,
            Self::Npc(_) => EntityKind::Npc,
            Self::Object(_) => EntityKind::Object,
        }
    }

    /// The raw ID.
    #[must_use]
    pub const fn id(self) -> u32 {
        match self {
            Self::Item(id) => id.get(),
            Self::Quest(id) => id.get(),
            Self::Npc(id) => id.get(),
            Self::Object(id) => id.get(),
        }
    }

    /// Parses `<kind>:<id>` with a non-zero decimal `u32` ID.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let (kind, id) = s.split_once(':')?;
        Some(Self::new(EntityKind::parse(kind)?, parse_id(id)?))
    }
}

impl fmt::Display for EntityRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind().as_str(), self.id())
    }
}

/// A non-zero decimal `u32` made only of ASCII digits.
pub(crate) fn parse_id(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok().filter(|&id| id != 0)
}

/// A name to search for, already prepared for matching.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NameQuery {
    text: String,
    kind: Option<EntityKind>,
}

impl NameQuery {
    /// Longest text worth searching; the longest real name is 74 characters.
    const MAX_CHARS: usize = 80;

    /// `None` when `raw` is too long or has nothing to search for.
    #[must_use]
    pub fn new(raw: &str, kind: Option<EntityKind>) -> Option<Self> {
        if raw.chars().count() > Self::MAX_CHARS {
            return None;
        }
        let text = prepare(raw);
        (!text.is_empty()).then_some(Self { text, kind })
    }

    /// The prepared text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The kind asked for, if any.
    #[must_use]
    pub const fn kind(&self) -> Option<EntityKind> {
        self.kind
    }
}

/// What a trigger asks for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Lookup {
    /// One entity by ID.
    Exact(EntityRef),
    /// Whatever best matches a name.
    Search(NameQuery),
}

/// A lookup found in a message, with its byte offset for ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Byte offset of the match in the message.
    pub offset: usize,
    /// What was asked for.
    pub lookup: Lookup,
}

/// Finds lookups in message text. Pure and synchronous.
pub trait LookupExtractor: Send + Sync {
    /// Lookups found in `text`, each with its byte offset.
    fn extract(&self, text: &str) -> Vec<Found>;
}

/// Blanks code blocks, inline code and spoilers (delimiters included) with
/// spaces, keeping the byte length so offsets stay valid. Unclosed
/// delimiters are left as text, as Discord shows them.
#[must_use]
pub fn strip_code(text: &str) -> String {
    let mut out = text.as_bytes().to_vec();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = bytes.get(i..).unwrap_or_default();
        let delim: &[u8] = if rest.starts_with(b"```") {
            b"```"
        } else if rest.starts_with(b"||") {
            b"||"
        } else if rest.starts_with(b"``") {
            b"``"
        } else if rest.starts_with(b"`") {
            b"`"
        } else {
            i += 1;
            continue;
        };
        let body = i + delim.len();
        match find(bytes, delim, body) {
            Some(close) => {
                let end = close + delim.len();
                out.get_mut(i..end)
                    .into_iter()
                    .flatten()
                    .for_each(|b| *b = b' ');
                i = end;
            }
            None => i = body,
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ItemId;

    #[test]
    fn entity_ref_round_trips() {
        let e = EntityRef::Item(ItemId::new(19019));
        assert_eq!(e.to_string(), "item:19019");
        assert_eq!(EntityRef::parse("item:19019"), Some(e));
        for bad in [
            "item:0",
            "item:",
            "spell:1",
            "item:4294967296",
            "Item:1",
            "item:1:2",
        ] {
            assert_eq!(EntityRef::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn strip_code_keeps_length_and_blanks_code() {
        let s = "a `x` b ```\nitem\n``` c ``y`` d";
        let out = strip_code(s);
        assert_eq!(out.len(), s.len());
        assert!(
            !out.contains('x') && !out.contains("item") && !out.contains('y') && !out.contains('`')
        );
        for (i, ch) in s.char_indices().filter(|(_, c)| "abcd".contains(*c)) {
            assert_eq!(out[i..].chars().next(), Some(ch), "kept at {i}");
        }
    }

    #[test]
    fn strip_code_blanks_spoilers() {
        let s = "see ||https://www.wowhead.com/forever/item=1|| ok";
        assert!(!strip_code(s).contains("wowhead"));
        assert!(strip_code(s).ends_with(" ok"));
    }

    #[test]
    fn strip_code_leaves_unclosed_delimiters() {
        assert_eq!(strip_code("a ` b"), "a ` b");
        assert_eq!(strip_code("a ``` b"), "a ``` b");
        assert_eq!(strip_code("a || b"), "a || b");
    }

    #[test]
    fn strip_code_blanks_multibyte_text_per_byte() {
        assert_eq!(strip_code("`é` x"), "     x");
    }

    #[test]
    fn entity_kinds_parse_lowercase_only() {
        assert_eq!(EntityKind::parse("npc"), Some(EntityKind::Npc));
        assert_eq!(EntityKind::parse("NPC"), None);
        assert_eq!(EntityKind::Object.as_str(), "object");
    }
}
