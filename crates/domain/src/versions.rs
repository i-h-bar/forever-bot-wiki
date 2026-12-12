//! Versions of the upstream data sources.

/// A forever-db data release, e.g. `2026.12.1` (tag `data-v2026.12.1`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ForeverDbVersion(pub String);

impl ForeverDbVersion {
    const PREFIX: &'static str = "data-v";

    /// Accepts only release tags of the form `data-v<version>`.
    #[must_use]
    pub fn parse_tag(tag: &str) -> Option<Self> {
        let v = tag.strip_prefix(Self::PREFIX)?;
        let ok = !v.is_empty()
            && v.split('.')
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
        ok.then(|| Self(v.to_owned()))
    }

    /// The release tag for this version.
    #[must_use]
    pub fn tag(&self) -> String {
        format!("{}{}", Self::PREFIX, self.0)
    }
}

/// A full git commit SHA of the Polestar item database.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ItemDbCommit(pub String);

impl ItemDbCommit {
    /// Accepts exactly 40 lowercase hexadecimal characters.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let ok = s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        ok.then(|| Self(s.to_owned()))
    }
}

/// The versions of both Polestar sources a run ingested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceVersions {
    /// The forever-db release.
    pub forever_db: ForeverDbVersion,
    /// The item database commit.
    pub item_db: ItemDbCommit,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forever_db_tag_round_trips_and_rejects_other_tags() {
        let v = ForeverDbVersion::parse_tag("data-v2026.12.1").unwrap();
        assert_eq!(v.tag(), "data-v2026.12.1");
        assert!(ForeverDbVersion::parse_tag("lib-v1.2026.10.1").is_none());
        assert!(ForeverDbVersion::parse_tag("v0.4.5").is_none());
    }

    #[test]
    fn item_db_commit_requires_40_lowercase_hex() {
        assert!(ItemDbCommit::parse("a0e7745a0a2c07dce88ecc27cc72df2747655854").is_some());
        assert!(ItemDbCommit::parse("a0e7745").is_none());
        assert!(ItemDbCommit::parse("A0E7745A0A2C07DCE88ECC27CC72DF2747655854").is_none());
    }
}
