//! forever-db releases: discovery, checksummed download and table parsing.

use std::io::{Cursor, Read};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;
use wowbot_domain::{ClientBuild, ForeverDbVersion};
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::ports::ForeverDbSource;
use wowbot_ingest_core::records::ForeverDbData;

use crate::Polestar;
use crate::forever_db_dto::{
    Index, ItemRow, ItemSourceRow, NpcRow, ObjectRow, QuestEndRow, QuestObjectiveRow,
    QuestPrereqRow, QuestRewardRow, QuestRow, QuestStartRow, Row, SpawnRow, StepRow, UiMapRow,
};

const SUPPORTED_SCHEMA: u32 = 1;
const ROOT: &str = "forever-db";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: Url,
}

fn parse_err(what: &str, line: Option<usize>, message: impl Into<String>) -> SourceError {
    SourceError::Parse {
        what: what.to_owned(),
        line,
        message: message.into(),
    }
}

/// Finds `<hex>  <file>` in a `SHA256SUMS` listing.
fn expected_sum<'a>(sums: &'a str, file: &str) -> Option<&'a str> {
    sums.lines().find_map(|l| {
        let (hash, name) = l.split_once(char::is_whitespace)?;
        (name.trim_start().trim_start_matches('*') == file).then_some(hash)
    })
}

struct Archive(zip::ZipArchive<Cursor<Vec<u8>>>);

impl Archive {
    fn read(&mut self, name: &str) -> Result<String, SourceError> {
        let full = format!("{ROOT}/{name}");
        let mut file = self
            .0
            .by_name(&full)
            .map_err(|e| parse_err(&full, None, e.to_string()))?;
        let mut text = String::new();
        file.read_to_string(&mut text)
            .map_err(|e| parse_err(&full, None, e.to_string()))?;
        Ok(text)
    }

    fn table<R: Row>(&mut self, table: &str) -> Result<Vec<R::Out>, SourceError> {
        let what = format!("{table}.jsonl");
        let text = self.read(&format!("data/{what}"))?;
        text.lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(i, l)| {
                let line = Some(i + 1);
                let row: R =
                    serde_json::from_str(l).map_err(|e| parse_err(&what, line, e.to_string()))?;
                row.convert().map_err(|m| parse_err(&what, line, m))
            })
            .collect()
    }
}

impl Polestar {
    async fn release(&self, tag: &str) -> Result<Release, SourceError> {
        self.gh
            .get_json(&self.api(&format!("releases/tags/{tag}"))?)
            .await
    }

    async fn asset(&self, release: &Release, name: &str) -> Result<Vec<u8>, SourceError> {
        let asset = release
            .assets
            .iter()
            .find(|a| a.name == name)
            .ok_or_else(|| {
                parse_err(
                    &release.tag_name,
                    None,
                    format!("release has no asset {name}"),
                )
            })?;
        self.gh.get_bytes(&asset.browser_download_url).await
    }
}

impl ForeverDbSource for Polestar {
    async fn latest_version(&self) -> Result<ForeverDbVersion, SourceError> {
        let releases: Vec<Release> = self
            .gh
            .get_json(&self.api("releases?per_page=100")?)
            .await?;
        releases
            .iter()
            .find_map(|r| ForeverDbVersion::parse_tag(&r.tag_name))
            .ok_or_else(|| parse_err("releases", None, "no data-v release found"))
    }

    async fn load(&self, v: &ForeverDbVersion) -> Result<ForeverDbData, SourceError> {
        let release = self.release(&v.tag()).await?;
        let zip_name = format!("forever-db-{}.zip", v.0);
        let zip = self.asset(&release, &zip_name).await?;
        let sums = self.asset(&release, "SHA256SUMS").await?;
        let sums = String::from_utf8_lossy(&sums);
        let actual = hex::encode(Sha256::digest(&zip));
        if expected_sum(&sums, &zip_name).is_none_or(|h| !h.eq_ignore_ascii_case(&actual)) {
            return Err(SourceError::Checksum { file: zip_name });
        }

        let archive = zip::ZipArchive::new(Cursor::new(zip))
            .map_err(|e| parse_err(&zip_name, None, e.to_string()))?;
        let mut a = Archive(archive);
        let index: Index = serde_json::from_str(&a.read("index.json")?)
            .map_err(|e| parse_err("index.json", None, e.to_string()))?;
        if index.schema_version != SUPPORTED_SCHEMA {
            return Err(SourceError::UnsupportedSchema(index.schema_version));
        }
        if index.version != v.0 {
            return Err(parse_err(
                "index.json",
                None,
                format!("version {} does not match release {}", index.version, v.0),
            ));
        }
        let client_build = ClientBuild::parse(&index.client_build)
            .map_err(|e| parse_err("index.json", None, e.to_string()))?;

        Ok(ForeverDbData {
            version: v.clone(),
            client_build,
            items: a.table::<ItemRow>("item")?,
            npcs: a.table::<NpcRow>("npc")?,
            objects: a.table::<ObjectRow>("object")?,
            quests: a.table::<QuestRow>("quest")?,
            quest_starts: a.table::<QuestStartRow>("quest_start")?,
            quest_ends: a.table::<QuestEndRow>("quest_end")?,
            quest_objectives: a.table::<QuestObjectiveRow>("quest_objective")?,
            quest_prereqs: a.table::<QuestPrereqRow>("quest_prereq")?,
            quest_rewards: a.table::<QuestRewardRow>("quest_reward")?,
            quest_steps: a.table::<StepRow>("step")?,
            item_sources: a.table::<ItemSourceRow>("item_source")?,
            spawns: a.table::<SpawnRow>("spawn")?,
            map_frames: a.table::<UiMapRow>("ui_map")?,
        })
    }
}
