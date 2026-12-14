//! A polite, retrying HTTP client for wago.tools.

use std::collections::BTreeMap;
use std::time::Duration;

use reqwest::{Client, Response};
use serde::Deserialize;
use url::Url;
use wowbot_domain::ClientBuild;
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::ports::{ClientTablesSource, Product};
use wowbot_ingest_core::records::{ClientSpell, EraClientTables, ForeverClientTables};

use crate::WagoConfig;
use crate::tables;

const ATTEMPTS: u32 = 3;

/// wago.tools.
#[derive(Debug, Clone)]
pub struct Wago {
    client: Client,
    base: Url,
    retry_delay: Duration,
}

#[derive(Deserialize)]
struct BuildEntry {
    version: String,
}

fn http_err(url: &Url, e: &impl std::fmt::Display) -> SourceError {
    SourceError::Http {
        url: url.to_string(),
        message: e.to_string(),
    }
}

/// A request error as its cause chain, without any URL: redirect targets are
/// signed and change every run, which would make every failure look new.
fn request_err(url: &Url, e: reqwest::Error) -> SourceError {
    let e = e.without_url();
    let mut message = e.to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    SourceError::Http {
        url: url.to_string(),
        message,
    }
}

const fn product_key(p: Product) -> &'static str {
    match p {
        Product::Forever => "wowf",
        Product::ClassicEra => "wow_classic_era",
    }
}

impl Wago {
    /// Builds the HTTP client.
    ///
    /// # Errors
    /// [`SourceError::Http`] if the client cannot be built.
    pub fn new(cfg: WagoConfig) -> Result<Self, SourceError> {
        let client = Client::builder()
            .user_agent(cfg.user_agent)
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| http_err(&cfg.base, &e))?;
        Ok(Self {
            client,
            base: cfg.base,
            retry_delay: cfg.retry_delay,
        })
    }

    fn url(&self, path: &str) -> Result<Url, SourceError> {
        self.base.join(path).map_err(|e| http_err(&self.base, &e))
    }

    async fn send(&self, url: &Url) -> Result<Response, SourceError> {
        let mut delay = self.retry_delay;
        let mut attempt = 1;
        loop {
            let result = self.client.get(url.clone()).send().await;
            let retryable = match &result {
                Ok(r) => r.status().is_server_error(),
                Err(e) => e.is_connect() || e.is_timeout(),
            };
            if !retryable || attempt >= ATTEMPTS {
                let resp = result.map_err(|e| request_err(url, e))?;
                let status = resp.status();
                return if status.is_success() {
                    Ok(resp)
                } else {
                    Err(SourceError::Status {
                        url: url.to_string(),
                        status: status.as_u16(),
                    })
                };
            }
            tracing::warn!(%url, attempt, "request failed; retrying");
            tokio::time::sleep(delay).await;
            delay *= 2;
            attempt += 1;
        }
    }

    async fn get_bytes(&self, url: &Url) -> Result<Vec<u8>, SourceError> {
        let resp = self.send(url).await?;
        Ok(resp
            .bytes()
            .await
            .map_err(|e| request_err(url, e))?
            .to_vec())
    }

    /// Downloads one table's CSV at a build.
    async fn table(&self, table: &str, build: &ClientBuild) -> Result<Vec<u8>, SourceError> {
        let mut url = self.url(&format!("db2/{table}/csv"))?;
        url.query_pairs_mut()
            .append_pair("build", &build.to_string());
        self.get_bytes(&url).await
    }
}

impl Wago {
    async fn spells(&self, b: &ClientBuild) -> Result<Vec<ClientSpell>, SourceError> {
        tables::spells(&tables::SpellTables {
            spell: &self.table("Spell", b).await?,
            effect: &self.table("SpellEffect", b).await?,
            misc: &self.table("SpellMisc", b).await?,
            duration: &self.table("SpellDuration", b).await?,
        })
    }
}

impl ClientTablesSource for Wago {
    async fn builds(&self, p: Product) -> Result<Vec<ClientBuild>, SourceError> {
        let url = self.url("api/builds")?;
        let bytes = self.get_bytes(&url).await?;
        let mut all: BTreeMap<String, Vec<BuildEntry>> =
            serde_json::from_slice(&bytes).map_err(|e| SourceError::Parse {
                what: url.to_string(),
                line: None,
                message: e.to_string(),
            })?;
        Ok(all
            .remove(product_key(p))
            .unwrap_or_default()
            .iter()
            .filter_map(|b| ClientBuild::parse(&b.version).ok())
            .collect())
    }

    async fn load_forever(&self, b: &ClientBuild) -> Result<ForeverClientTables, SourceError> {
        let items = tables::item_sparse(&self.table("ItemSparse", b).await?)?;
        let item_classes = tables::items(&self.table("Item", b).await?)?;
        let effects = tables::item_effects(&self.table("ItemEffect", b).await?)?;
        let links = tables::item_x_effects(&self.table("ItemXItemEffect", b).await?)?;
        let spell_names = tables::spell_names(&self.table("SpellName", b).await?)?;
        let spells = self.spells(b).await?;
        let icon_files = tables::icon_files(&self.table("ManifestInterfaceData", b).await?)?;
        let zones = tables::ui_maps(&self.table("UiMap", b).await?)?;
        let maps = tables::maps(&self.table("Map", b).await?)?;
        let areas = tables::areas(&self.table("AreaTable", b).await?)?;
        let factions = tables::factions(&self.table("Faction", b).await?)?;
        Ok(ForeverClientTables {
            build: b.clone(),
            items,
            item_classes,
            effects: tables::join_effects(&links, &effects),
            spell_names,
            spells,
            icon_files,
            zones,
            maps,
            areas,
            factions,
        })
    }

    async fn load_era(&self, b: &ClientBuild) -> Result<EraClientTables, SourceError> {
        let items = tables::item_sparse(&self.table("ItemSparse", b).await?)?;
        let effects = tables::era_item_effects(&self.table("ItemEffect", b).await?)?;
        let spell_names = tables::spell_names(&self.table("SpellName", b).await?)?;
        let spells = self.spells(b).await?;
        Ok(EraClientTables {
            build: b.clone(),
            items,
            effects,
            spell_names,
            spells,
        })
    }
}
