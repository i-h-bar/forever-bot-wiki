//! Polestar's item database (`addon/Polestar_ItemDB`), read at a commit.

use serde::Deserialize;
use wowbot_domain::ItemDbCommit;
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::ports::ItemStatsSource;
use wowbot_ingest_core::records::ItemDbData;

use crate::Polestar;
use crate::item_db_parse::parse_item_db;

const DIR: &str = "addon/Polestar_ItemDB";

#[derive(Deserialize)]
struct Commit {
    sha: String,
}

impl Polestar {
    async fn item_file(&self, commit: &ItemDbCommit, file: &str) -> Result<String, SourceError> {
        let url = self.raw(&format!("{}/{DIR}/{file}", commit.0))?;
        let bytes = self.gh.get_bytes(&url).await?;
        String::from_utf8(bytes).map_err(|e| SourceError::Parse {
            what: file.to_owned(),
            line: None,
            message: e.to_string(),
        })
    }
}

impl ItemStatsSource for Polestar {
    async fn latest_version(&self) -> Result<ItemDbCommit, SourceError> {
        let url = self.api(&format!("commits?path={DIR}&per_page=1"))?;
        let commits: Vec<Commit> = self.gh.get_json(&url).await?;
        let sha = commits.first().map_or("", |c| c.sha.as_str());
        ItemDbCommit::parse(sha).ok_or_else(|| SourceError::Parse {
            what: url.to_string(),
            line: None,
            message: format!("no commit sha for {DIR} (got {sha:?})"),
        })
    }

    async fn load(&self, v: &ItemDbCommit) -> Result<ItemDbData, SourceError> {
        let base = parse_item_db(&self.item_file(v, "Items.lua").await?, "Items.lua")?;
        let forever = parse_item_db(&self.item_file(v, "Forever.lua").await?, "Forever.lua")?;
        Ok(ItemDbData {
            commit: v.clone(),
            base,
            forever,
        })
    }
}
