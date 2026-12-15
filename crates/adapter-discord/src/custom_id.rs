//! Stateless component IDs (spec 10): every click carries what it points to.

use wowbot_domain::{EntityRef, Relation, RelationKind};

/// What a component points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentId {
    /// A select menu listing one page of a relation.
    Relation {
        /// The relation listed.
        relation: Relation,
        /// The page listed.
        page: u16,
    },
    /// A previous or next button: open this page of the relation.
    Page {
        /// The relation listed.
        relation: Relation,
        /// The page to open.
        page: u16,
    },
    /// The share button on an ephemeral view.
    Share(EntityRef),
    /// The "Did you mean…" menu.
    Pick,
}

fn relation_parts(r: Relation, page: u16) -> String {
    format!(
        "{}:{}:{}:{page}",
        r.parent.kind().as_str(),
        r.parent.id(),
        r.kind.slug()
    )
}

fn parse_page(s: &str) -> Option<u16> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn parse_relation(kind: &str, id: &str, slug: &str, page: &str) -> Option<(Relation, u16)> {
    let parent = EntityRef::parse(&format!("{kind}:{id}"))?;
    let relation = Relation::new(parent, RelationKind::from_slug(slug)?)?;
    Some((relation, parse_page(page)?))
}

impl ComponentId {
    /// The `custom_id` string.
    #[must_use]
    pub fn encode(&self) -> String {
        match *self {
            Self::Relation { relation, page } => {
                format!("v1:rel:{}", relation_parts(relation, page))
            }
            Self::Page { relation, page } => format!("v1:page:{}", relation_parts(relation, page)),
            Self::Share(e) => format!("v1:share:{e}"),
            Self::Pick => "v1:pick".to_owned(),
        }
    }

    /// Parses a `custom_id`; `None` for anything malformed or from another version.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let parts: Vec<&str> = s.split(':').collect();
        match parts.as_slice() {
            ["v1", "rel", kind, id, slug, page] => {
                let (relation, page) = parse_relation(kind, id, slug, page)?;
                Some(Self::Relation { relation, page })
            }
            ["v1", "page", kind, id, slug, page] => {
                let (relation, page) = parse_relation(kind, id, slug, page)?;
                Some(Self::Page { relation, page })
            }
            ["v1", "share", kind, id] => EntityRef::parse(&format!("{kind}:{id}")).map(Self::Share),
            ["v1", "pick"] => Some(Self::Pick),
            _ => None,
        }
    }
}

/// A select option's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionValue {
    /// Open this entity.
    Entity(EntityRef),
    /// Open the full list of the relation.
    More,
}

impl OptionValue {
    /// The option's `value` string.
    #[must_use]
    pub fn encode(&self) -> String {
        match self {
            Self::Entity(e) => e.to_string(),
            Self::More => "more".to_owned(),
        }
    }

    /// Parses an option value.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        if s == "more" {
            Some(Self::More)
        } else {
            EntityRef::parse(s).map(Self::Entity)
        }
    }
}
