//! Configuration from the environment.

use std::fmt;

use url::Url;

/// A configuration problem. Messages name the variable, never its value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// A required variable is unset or empty.
    #[error("{0} must be set")]
    Missing(&'static str),
    /// A variable is not a valid URL.
    #[error("{0} is not a valid URL")]
    BadUrl(&'static str),
}

/// Ingest settings.
#[derive(Clone)]
pub struct Config {
    /// Postgres connection URL (secret).
    pub database_url: String,
    /// Apply even when sources are unchanged.
    pub force: bool,
    /// Skip the ±10% row count check.
    pub skip_count_check: bool,
    /// Discord webhook for failure alerts (secret).
    pub alert_webhook_url: Option<Url>,
    /// GitHub token for the API (secret).
    pub github_token: Option<String>,
    /// Polestar repository.
    pub polestar_repo: String,
    /// GitHub API base.
    pub github_api_url: Url,
    /// GitHub raw file base.
    pub github_raw_url: Url,
    /// wago.tools base.
    pub wago_url: Url,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"<redacted>")
            .field("force", &self.force)
            .field("skip_count_check", &self.skip_count_check)
            .field(
                "alert_webhook_url",
                &self.alert_webhook_url.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "github_token",
                &self.github_token.as_ref().map(|_| "<redacted>"),
            )
            .field("polestar_repo", &self.polestar_repo)
            .field("github_api_url", &self.github_api_url.as_str())
            .field("github_raw_url", &self.github_raw_url.as_str())
            .field("wago_url", &self.wago_url.as_str())
            .finish()
    }
}

impl Config {
    /// Reads settings through `get` (the process environment in production).
    ///
    /// # Errors
    /// [`ConfigError`] for a missing `DATABASE_URL` or any invalid URL.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let var = |k: &str| get(k).filter(|v| !v.trim().is_empty());
        let flag = |k: &str| var(k).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let url = |k: &'static str, default: &str| {
            Url::parse(&var(k).unwrap_or_else(|| default.to_owned()))
                .map_err(|_| ConfigError::BadUrl(k))
        };
        Ok(Self {
            database_url: var("DATABASE_URL").ok_or(ConfigError::Missing("DATABASE_URL"))?,
            force: flag("INGEST_FORCE"),
            skip_count_check: flag("INGEST_SKIP_COUNT_CHECK"),
            alert_webhook_url: var("ALERT_WEBHOOK_URL")
                .map(|u| Url::parse(&u).map_err(|_| ConfigError::BadUrl("ALERT_WEBHOOK_URL")))
                .transpose()?,
            github_token: var("GITHUB_TOKEN"),
            polestar_repo: var("POLESTAR_REPO").unwrap_or_else(|| "fitzforge/polestar".to_owned()),
            github_api_url: url("GITHUB_API_URL", "https://api.github.com")?,
            github_raw_url: url("GITHUB_RAW_URL", "https://raw.githubusercontent.com")?,
            wago_url: url("WAGO_URL", "https://wago.tools")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |key| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }

    #[test]
    fn requires_database_url() {
        assert_eq!(
            Config::from_env(env(&[])).unwrap_err(),
            ConfigError::Missing("DATABASE_URL")
        );
    }

    #[test]
    fn flags_and_defaults() {
        let c = Config::from_env(env(&[
            ("DATABASE_URL", "postgres://x"),
            ("INGEST_FORCE", "1"),
            ("INGEST_SKIP_COUNT_CHECK", "no"),
        ]))
        .unwrap();
        assert!(c.force && !c.skip_count_check);
        assert_eq!(c.polestar_repo, "fitzforge/polestar");
        assert_eq!(c.wago_url.as_str(), "https://wago.tools/");
        assert_eq!(c.github_api_url.as_str(), "https://api.github.com/");
        assert_eq!(
            c.github_raw_url.as_str(),
            "https://raw.githubusercontent.com/"
        );
        assert!(c.alert_webhook_url.is_none() && c.github_token.is_none());
    }

    #[test]
    fn true_is_on_too() {
        let c = Config::from_env(env(&[
            ("DATABASE_URL", "postgres://x"),
            ("INGEST_SKIP_COUNT_CHECK", "true"),
        ]))
        .unwrap();
        assert!(c.skip_count_check && !c.force);
    }

    #[test]
    fn bad_webhook_url_is_rejected_without_echoing_it() {
        let e = Config::from_env(env(&[
            ("DATABASE_URL", "postgres://x"),
            ("ALERT_WEBHOOK_URL", "not a url"),
        ]))
        .unwrap_err();
        assert_eq!(e, ConfigError::BadUrl("ALERT_WEBHOOK_URL"));
        assert!(!e.to_string().contains("not a url"));
    }

    #[test]
    fn debug_hides_secrets() {
        let c = Config::from_env(env(&[
            ("DATABASE_URL", "postgres://u:hunter2@h/db"),
            ("GITHUB_TOKEN", "ghp_secret"),
            (
                "ALERT_WEBHOOK_URL",
                "https://discord.com/api/webhooks/1/zq9webhooksecret",
            ),
        ]))
        .unwrap();
        let shown = format!("{c:?}");
        assert!(
            !shown.contains("hunter2")
                && !shown.contains("ghp_secret")
                && !shown.contains("zq9webhooksecret"),
            "{shown}"
        );
    }
}
