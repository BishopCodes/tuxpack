//! Minimal client for the CurseForge Core API (https://docs.curseforge.com/rest-api/).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

const BASE: &str = "https://api.curseforge.com";
pub const WOW_GAME_ID: i64 = 1;
/// CurseForge `releaseType`: 1 = release, 2 = beta, 3 = alpha.
const RELEASE: i64 = 1;

#[derive(Debug, Deserialize)]
struct Envelope<T> {
    data: T,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionType {
    pub id: i64,
    pub name: String,
    pub slug: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Links {
    pub website_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Logo {
    pub thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Author {
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileIndex {
    pub game_version: String,
    pub file_id: i64,
    pub filename: String,
    pub release_type: i64,
    pub game_version_type_id: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mod {
    pub id: i64,
    pub game_id: i64,
    pub name: String,
    pub slug: String,
    pub summary: String,
    pub download_count: f64,
    pub links: Links,
    pub logo: Option<Logo>,
    pub authors: Vec<Author>,
    pub latest_files_indexes: Vec<FileIndex>,
    pub date_modified: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct File {
    pub id: i64,
    pub game_id: i64,
    pub display_name: String,
    pub file_name: String,
    pub release_type: i64,
    pub file_date: String,
    pub download_url: Option<String>,
    pub game_versions: Vec<String>,
    /// The addon folders in the file's zip, with each folder's fingerprint.
    pub modules: Vec<Module>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Module {
    pub name: String,
    pub fingerprint: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FingerprintMatch {
    /// The mod id.
    pub id: i64,
    pub file: File,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct FingerprintMatches {
    exact_matches: Vec<FingerprintMatch>,
}

/// CurseForge's curated lists for a game, from `POST /v1/mods/featured`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Featured {
    pub featured: Vec<Mod>,
    pub popular: Vec<Mod>,
    pub recently_updated: Vec<Mod>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pagination {
    pub index: i64,
    pub page_size: i64,
    pub result_count: i64,
    pub total_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub data: Vec<Mod>,
    pub pagination: Pagination,
}

impl Mod {
    /// Newest file for the given flavor, preferring stable releases over betas/alphas.
    pub fn latest_file(&self, game_version_type_id: Option<i64>) -> Option<&FileIndex> {
        let for_flavor = |f: &&FileIndex| {
            game_version_type_id.is_none() || f.game_version_type_id == game_version_type_id
        };
        let newest = |only_release: bool| {
            self.latest_files_indexes
                .iter()
                .filter(for_flavor)
                .filter(|f| !only_release || f.release_type == RELEASE)
                .max_by_key(|f| f.file_id)
        };
        newest(true).or_else(|| newest(false))
    }
}

pub struct Client<'a> {
    http: &'a reqwest::Client,
    api_key: &'a str,
}

impl<'a> Client<'a> {
    pub fn new(http: &'a reqwest::Client, api_key: &'a str) -> Self {
        Self { http, api_key }
    }

    async fn send<T: for<'de> Deserialize<'de>>(&self, req: reqwest::RequestBuilder) -> Result<T> {
        let resp = req
            .header("x-api-key", self.api_key)
            .header("Accept", "application/json")
            .send()
            .await?;
        let status = resp.status();
        if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(Error::Forbidden);
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(Error::msg(format!("CurseForge returned {status}: {body}")));
        }
        Ok(resp.json().await?)
    }

    pub async fn version_types(&self) -> Result<Vec<VersionType>> {
        let url = format!("{BASE}/v1/games/{WOW_GAME_ID}/version-types");
        let env: Envelope<Vec<VersionType>> = self.send(self.http.get(url)).await?;
        Ok(env.data)
    }

    pub async fn search(
        &self,
        query: &str,
        game_version_type_id: Option<i64>,
        index: i64,
        page_size: i64,
    ) -> Result<SearchPage> {
        let mut params: Vec<(&str, String)> = vec![
            ("gameId", WOW_GAME_ID.to_string()),
            ("searchFilter", query.to_string()),
            ("sortField", "2".into()), // popularity
            ("sortOrder", "desc".into()),
            ("index", index.to_string()),
            ("pageSize", page_size.clamp(1, 50).to_string()),
        ];
        if let Some(id) = game_version_type_id {
            params.push(("gameVersionTypeId", id.to_string()));
        }
        let req = self.http.get(format!("{BASE}/v1/mods/search")).query(&params);
        // Some keys are refused search while every other endpoint works for them.
        self.send(req).await.map_err(|e| match e {
            Error::Forbidden => Error::msg(
                "CurseForge doesn't allow search with this API key, though it works for everything else. \
                 You can still install from the lists below, or enter an addon's Project ID \
                 (shown on its CurseForge page under \"About Project\").",
            ),
            e => e,
        })
    }

    pub async fn featured(&self, game_version_type_id: Option<i64>) -> Result<Featured> {
        let req = self.http.post(format!("{BASE}/v1/mods/featured")).json(&serde_json::json!({
            "gameId": WOW_GAME_ID,
            "excludedModIds": [],
            "gameVersionTypeId": game_version_type_id,
        }));
        let env: Envelope<Featured> = self.send(req).await?;
        Ok(env.data)
    }

    pub async fn get_mod(&self, mod_id: i64) -> Result<Mod> {
        let env: Envelope<Mod> = self.send(self.http.get(format!("{BASE}/v1/mods/{mod_id}"))).await?;
        Ok(env.data)
    }

    pub async fn get_mods(&self, mod_ids: &[i64]) -> Result<Vec<Mod>> {
        if mod_ids.is_empty() {
            return Ok(vec![]);
        }
        let req = self
            .http
            .post(format!("{BASE}/v1/mods"))
            .json(&serde_json::json!({ "modIds": mod_ids }));
        let env: Envelope<Vec<Mod>> = self.send(req).await?;
        Ok(env.data)
    }

    /// WoW files whose addon folders exactly match the given folder fingerprints.
    pub async fn fingerprint_matches(&self, fingerprints: &[u32]) -> Result<Vec<FingerprintMatch>> {
        if fingerprints.is_empty() {
            return Ok(vec![]);
        }
        // The per-game `/v1/fingerprints/{gameId}` endpoint is refused for some keys that can
        // use this one, so query across games and keep the WoW results.
        let req = self
            .http
            .post(format!("{BASE}/v1/fingerprints"))
            .json(&serde_json::json!({ "fingerprints": fingerprints }));
        let env: Envelope<FingerprintMatches> = self.send(req).await?;
        Ok(env.data.exact_matches.into_iter().filter(|m| m.file.game_id == WOW_GAME_ID).collect())
    }

    pub async fn get_file(&self, mod_id: i64, file_id: i64) -> Result<File> {
        let url = format!("{BASE}/v1/mods/{mod_id}/files/{file_id}");
        let env: Envelope<File> = self.send(self.http.get(url)).await?;
        Ok(env.data)
    }

    /// Downloads a file, calling `on_progress(received, total)` after each chunk.
    /// Returning an error from the callback aborts the download with that error.
    pub async fn download(
        &self,
        file: &File,
        mut on_progress: impl FnMut(u64, Option<u64>) -> Result<()>,
    ) -> Result<Vec<u8>> {
        // Authors who opt out of third-party distribution get a null downloadUrl; the
        // CDN path is predictable from the file id, which other managers rely on too.
        let url = file.download_url.clone().unwrap_or_else(|| {
            format!(
                "https://edge.forgecdn.net/files/{}/{}/{}",
                file.id / 1000,
                file.id % 1000,
                file.file_name
            )
        });
        let mut req = self.http.get(&url);
        // The CDN requires the API key (since July 2026); only send it to CurseForge's hosts.
        if reqwest::Url::parse(&url).is_ok_and(|u| u.host_str().is_some_and(|h| h.ends_with(".forgecdn.net"))) {
            req = req.header("x-api-key", self.api_key);
        }
        let resp = req.send().await?;
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(Error::msg("CurseForge's download server rejected the API key."));
        }
        let mut resp = resp.error_for_status()?;
        let total = resp.content_length();
        let mut bytes = Vec::with_capacity(total.unwrap_or(0) as usize);
        on_progress(0, total)?;
        while let Some(chunk) = resp.chunk().await? {
            bytes.extend_from_slice(&chunk);
            on_progress(bytes.len() as u64, total)?;
        }
        Ok(bytes)
    }
}
