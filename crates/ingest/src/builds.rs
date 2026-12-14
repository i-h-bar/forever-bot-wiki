//! Choosing which client build's tables to read.

use wowbot_domain::ClientBuild;

/// The build chosen for a target, and how it relates to the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildChoice {
    /// The target build itself.
    Exact(ClientBuild),
    /// The newest build older than the target.
    Older(ClientBuild),
    /// Every build is newer than the target: the newest one.
    Newest(ClientBuild),
}

impl BuildChoice {
    /// The chosen build.
    #[must_use]
    pub const fn build(&self) -> &ClientBuild {
        match self {
            Self::Exact(b) | Self::Older(b) | Self::Newest(b) => b,
        }
    }
}

/// Picks the target build if available, else the newest older one, else the
/// newest overall; `None` when there are no builds.
#[must_use]
pub fn choose_build(target: &ClientBuild, available: &[ClientBuild]) -> Option<BuildChoice> {
    if available.contains(target) {
        return Some(BuildChoice::Exact(target.clone()));
    }
    if let Some(older) = available.iter().filter(|b| *b < target).max() {
        return Some(BuildChoice::Older(older.clone()));
    }
    available.iter().max().cloned().map(BuildChoice::Newest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(s: &str) -> ClientBuild {
        ClientBuild::parse(s).unwrap()
    }

    #[test]
    fn exact_build_wins() {
        let c = choose_build(&b("1.60.1.71346"), &[b("1.60.1.71309"), b("1.60.1.71346")]).unwrap();
        assert_eq!(c, BuildChoice::Exact(b("1.60.1.71346")));
    }

    #[test]
    fn falls_back_to_newest_older() {
        let c = choose_build(
            &b("1.60.1.71346"),
            &[b("1.60.1.71139"), b("1.60.1.71309"), b("1.60.1.71400")],
        )
        .unwrap();
        assert_eq!(c, BuildChoice::Older(b("1.60.1.71309")));
    }

    #[test]
    fn falls_back_to_newest_when_all_are_newer() {
        assert_eq!(
            choose_build(&b("1.60.1.71346"), &[b("1.60.1.71400"), b("1.60.1.71500")]),
            Some(BuildChoice::Newest(b("1.60.1.71500")))
        );
    }

    #[test]
    fn none_without_builds() {
        assert_eq!(choose_build(&b("1.60.1.71346"), &[]), None);
    }
}
