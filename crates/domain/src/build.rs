//! Client build numbers such as `1.60.1.71346`.

use std::fmt;

/// A game client build: four numeric parts, ordered part by part.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ClientBuild([u32; 4]);

/// A string that is not four dot-separated unsigned numbers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a client build: {0:?}")]
pub struct ParseBuildError(pub String);

impl ClientBuild {
    /// Parses `major.minor.patch.build`.
    ///
    /// # Errors
    /// [`ParseBuildError`] unless the input is exactly four dot-separated
    /// decimal numbers that fit in `u32`.
    pub fn parse(s: &str) -> Result<Self, ParseBuildError> {
        let err = || ParseBuildError(s.to_owned());
        let mut parts = [0_u32; 4];
        let mut it = s.split('.');
        for slot in &mut parts {
            let p = it.next().ok_or_else(err)?;
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return Err(err());
            }
            *slot = p.parse().map_err(|_| err())?;
        }
        if it.next().is_some() {
            return Err(err());
        }
        Ok(Self(parts))
    }
}

impl fmt::Display for ClientBuild {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch, build] = self.0;
        write!(f, "{major}.{minor}.{patch}.{build}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_parses_and_orders_numerically() {
        let a = ClientBuild::parse("1.60.1.9").unwrap();
        let b = ClientBuild::parse("1.60.1.10").unwrap();
        assert!(a < b);
        assert_eq!(b.to_string(), "1.60.1.10");
    }

    #[test]
    fn build_rejects_bad_input() {
        for bad in ["", "1.60.1", "1.60.1.x", "1.60.1.2.3", " 1.60.1.2"] {
            assert!(ClientBuild::parse(bad).is_err(), "{bad}");
        }
    }
}
