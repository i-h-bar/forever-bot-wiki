//! Configuration from the environment.

use std::fmt;
use std::net::SocketAddr;

use url::Url;

/// A configuration problem. Messages name the variable, never its value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// A required variable is unset or empty.
    #[error("{0} must be set")]
    Missing(&'static str),
    /// `DATABASE_URL` is not a `postgres://` URL.
    #[error("DATABASE_URL is not a postgres:// URL")]
    BadUrl,
    /// `PROBE_ADDR` is not an `ip:port` address.
    #[error("PROBE_ADDR is not an ip:port address")]
    BadAddr,
}

/// Bot settings.
#[derive(Clone)]
pub struct Config {
    /// Discord bot token (secret).
    pub discord_token: String,
    /// Postgres URL for the read-only role (its password is secret).
    pub database_url: String,
    /// Where the probe server listens.
    pub probe_addr: SocketAddr,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let db = Url::parse(&self.database_url).map_or_else(
            |_| "<redacted>".to_owned(),
            |mut u| {
                if u.password().is_some() {
                    let _ = u.set_password(Some("redacted"));
                }
                u.to_string()
            },
        );
        f.debug_struct("Config")
            .field("discord_token", &"<redacted>")
            .field("database_url", &db)
            .field("probe_addr", &self.probe_addr)
            .finish()
    }
}

impl Config {
    /// Reads settings from the process environment.
    ///
    /// # Errors
    /// See [`Config::from_lookup`].
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Reads settings through `get`.
    ///
    /// # Errors
    /// `BOT_DATABASE_URL` is preferred over `DATABASE_URL`, so a shared `.env`
    /// that also holds the ingest owner's URL still connects as the read-only role.
    ///
    /// [`ConfigError`] for a missing token or URL, a non-Postgres URL, or a bad probe address.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let var = |k: &str| get(k).filter(|v| !v.trim().is_empty());
        let discord_token = var("DISCORD_TOKEN").ok_or(ConfigError::Missing("DISCORD_TOKEN"))?;
        let database_url = var("BOT_DATABASE_URL")
            .or_else(|| var("DATABASE_URL"))
            .ok_or(ConfigError::Missing("DATABASE_URL"))?;
        let scheme_ok = Url::parse(&database_url)
            .is_ok_and(|u| matches!(u.scheme(), "postgres" | "postgresql"));
        if !scheme_ok {
            return Err(ConfigError::BadUrl);
        }
        let probe_addr = var("PROBE_ADDR")
            .unwrap_or_else(|| "0.0.0.0:8080".to_owned())
            .parse()
            .map_err(|_| ConfigError::BadAddr)?;
        Ok(Self {
            discord_token,
            database_url,
            probe_addr,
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

    const TOKEN: (&str, &str) = ("DISCORD_TOKEN", "sekrit-token-123");
    const URL: (&str, &str) = (
        "DATABASE_URL",
        "postgres://wowbot_bot:pw-456@db:5432/wowbot",
    );

    #[test]
    fn reads_required_and_default_values() {
        let c = Config::from_lookup(env(&[TOKEN, URL])).unwrap();
        assert_eq!(c.discord_token, "sekrit-token-123");
        assert_eq!(c.database_url, URL.1);
        assert_eq!(c.probe_addr.to_string(), "0.0.0.0:8080");
        let c = Config::from_lookup(env(&[
            TOKEN,
            ("DATABASE_URL", "postgresql://h/db"),
            ("PROBE_ADDR", "127.0.0.1:9000"),
        ]))
        .unwrap();
        assert_eq!(c.probe_addr.to_string(), "127.0.0.1:9000");
    }

    #[test]
    fn missing_values_name_the_variable() {
        assert_eq!(
            Config::from_lookup(env(&[URL])).unwrap_err(),
            ConfigError::Missing("DISCORD_TOKEN")
        );
        assert_eq!(
            Config::from_lookup(env(&[TOKEN, ("DATABASE_URL", "  ")])).unwrap_err(),
            ConfigError::Missing("DATABASE_URL")
        );
    }

    #[test]
    fn bad_url_and_addr_are_rejected_without_echoing() {
        for bad in ["mysql://x", "not a url"] {
            let e = Config::from_lookup(env(&[TOKEN, ("DATABASE_URL", bad)])).unwrap_err();
            assert_eq!(e, ConfigError::BadUrl);
            assert!(!e.to_string().contains(bad));
        }
        let e = Config::from_lookup(env(&[TOKEN, URL, ("PROBE_ADDR", "nope")])).unwrap_err();
        assert_eq!(e, ConfigError::BadAddr);
        assert!(!e.to_string().contains("nope"));
    }

    #[test]
    fn bot_database_url_wins_over_database_url() {
        let bot = ("BOT_DATABASE_URL", "postgres://wowbot_bot@h/wowbot");
        let owner = ("DATABASE_URL", "postgres://wowbot_ingest@h/wowbot");
        let c = Config::from_lookup(env(&[TOKEN, owner, bot])).unwrap();
        assert_eq!(c.database_url, bot.1);
        let c = Config::from_lookup(env(&[TOKEN, bot])).unwrap();
        assert_eq!(c.database_url, bot.1);
        let c = Config::from_lookup(env(&[TOKEN, owner, ("BOT_DATABASE_URL", " ")])).unwrap();
        assert_eq!(c.database_url, owner.1);
    }

    #[test]
    fn debug_hides_secrets() {
        let shown = format!("{:?}", Config::from_lookup(env(&[TOKEN, URL])).unwrap());
        assert!(
            !shown.contains("sekrit-token-123") && !shown.contains("pw-456"),
            "{shown}"
        );
        assert!(shown.contains("db:5432"), "host stays visible: {shown}");
    }
}
