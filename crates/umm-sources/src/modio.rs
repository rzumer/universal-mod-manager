//! mod.io (`mod.io`): its REST API (`api.mod.io/v1`) for finding a game, browsing and
//! searching its mods, and a mod's files. Every request needs an API key: the user's own,
//! made at [`KEY_URL`], which only reads (60 requests a minute). Files download from the
//! links the API gives, each with an MD5 checksum to check it by.
//!
//! A game's requests go to its own address (`g-<game id>.modapi.io`): mod.io refuses newer
//! games' at `api.mod.io`, which still answers for the list of games. The key goes in each
//! request's query (`api_key=`), as mod.io asks; UMM keeps it out of the errors it shows.

use crate::net::{Http, NetError};
use crate::{query_escape, Site};
use serde_json::Value;

/// The website, for links shown to the user.
pub const SITE_URL: &str = "https://mod.io";
/// Where a user makes their API key.
pub const KEY_URL: &str = "https://mod.io/me/access";
/// For requests about no game in particular (the list of games).
const API_URL: &str = "https://api.mod.io/v1";

/// Where a request for `path` goes: a game's own address for a game's paths
/// (`games/<id>/...`), else [`API_URL`].
fn base(path: &str) -> String {
    let game = path
        .strip_prefix("games/")
        .and_then(|rest| rest.split('/').next())
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
    match game {
        Some(id) => format!("https://g-{id}.modapi.io/v1"),
        None => API_URL.to_string(),
    }
}

/// The most mods the API gives in one page.
pub const MAX_PER_PAGE: u32 = 100;

pub use crate::{plain_text, Result, SourceError};

/// Whether `key` looks like a mod.io API key: 32 letters and digits (mod.io's are hex).
pub fn key_shape_ok(key: &str) -> bool {
    (20..=64).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A game on mod.io.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    pub id: u64,
    pub name: String,
    /// Its page, `https://mod.io/g/<name_id>`.
    pub url: String,
    pub icon_url: Option<String>,
}

/// One file of a mod: one of its versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModFile {
    pub file_id: u64,
    /// The archive's name (`mymod_v2.zip`).
    pub name: String,
    pub version: Option<String>,
    pub changelog: String,
    pub size: u64,
    /// Unix time it was added.
    pub added: u64,
    /// Lower-case hex; empty when mod.io gives none.
    pub md5: String,
    /// Where it downloads from. For some games the link expires soon: ask for the file
    /// again right before downloading it.
    pub download_url: String,
    /// mod.io's virus scan: `Some(true)` clean, `Some(false)` flagged, `None` not scanned.
    pub clean: Option<bool>,
    /// The platform it is for, when it names platforms and not Windows or Linux.
    pub platform: Option<String>,
}

/// One mod in a list, with its live file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModSummary {
    pub mod_id: u64,
    pub game_id: u64,
    pub name: String,
    pub author: Option<String>,
    pub summary: String,
    pub logo_url: Option<String>,
    /// Its page, `https://mod.io/g/<game>/m/<mod>`.
    pub url: String,
    pub downloads: u64,
    pub subscribers: u64,
    /// "Very Positive", ...
    pub rating: Option<String>,
    /// Unix times.
    pub updated: u64,
    pub added: u64,
    /// Marked as having mature content (alcohol, drugs, violence, explicit).
    pub mature: bool,
    pub tags: Vec<String>,
    /// It requires other mods.
    pub has_dependencies: bool,
    /// The file mod.io offers now; `None` for a mod with no file.
    pub file: Option<ModFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModPage {
    pub total: u64,
    pub mods: Vec<ModSummary>,
}

/// A mod another requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub mod_id: u64,
    pub name: String,
    pub url: String,
}

/// A mod with what its page shows: its description, files and the mods it requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModDetails {
    pub summary: ModSummary,
    /// The description, as plain text.
    pub text: String,
    /// Newest first.
    pub files: Vec<ModFile>,
    pub dependencies: Vec<Dependency>,
}

/// How to order a game's mods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Downloads,
    Popular,
    Rating,
    Updated,
    Newest,
    Name,
}

impl Sort {
    fn key(self) -> &'static str {
        match self {
            Sort::Downloads => "-downloads_total",
            Sort::Popular => "-downloads_today",
            Sort::Rating => "-ratings_weighted_aggregate",
            Sort::Updated => "-date_updated",
            Sort::Newest => "-date_live",
            Sort::Name => "name",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Search {
    pub text: String,
    pub sort: Sort,
    /// From 1.
    pub page: u32,
    pub per_page: u32,
}

fn u(v: &Value, key: &str) -> u64 {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn opt(v: &Value, key: &str) -> Option<String> {
    Some(s(v, key)).filter(|x| !x.trim().is_empty())
}

/// The platform a file is for, from the platforms it names: `None` when it names none, or
/// names Windows or Linux.
fn platform_of(v: &Value) -> Option<String> {
    let names: Vec<String> = v
        .get("platforms")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|p| p.get("platform").and_then(Value::as_str))
        .map(str::to_ascii_lowercase)
        .collect();
    if names.is_empty() || names.iter().any(|p| p == "windows" || p == "linux") {
        return None;
    }
    Some(
        names
            .iter()
            .map(|p| match p.as_str() {
                "mac" => "Mac".to_string(),
                "ps4" | "ps5" => p.to_ascii_uppercase(),
                "xboxone" => "Xbox One".into(),
                "xboxseriesx" => "Xbox Series X|S".into(),
                "switch" => "Switch".into(),
                "android" => "Android".into(),
                "ios" => "iOS".into(),
                "oculus" => "Oculus".into(),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join(", "),
    )
}

fn file(v: &Value) -> ModFile {
    ModFile {
        file_id: u(v, "id"),
        name: s(v, "filename"),
        version: opt(v, "version"),
        changelog: plain_text(&s(v, "changelog")),
        size: u(v, "filesize"),
        added: u(v, "date_added"),
        md5: v
            .get("filehash")
            .map(|h| s(h, "md5").to_ascii_lowercase())
            .unwrap_or_default(),
        download_url: v
            .get("download")
            .map(|d| s(d, "binary_url"))
            .unwrap_or_default(),
        // Scanned (1): no threats (0) or not; else not known.
        clean: (u(v, "virus_status") == 1).then(|| u(v, "virus_positive") == 0),
        platform: platform_of(v),
    }
}

fn summary(v: &Value) -> ModSummary {
    let stats = v.get("stats");
    ModSummary {
        mod_id: u(v, "id"),
        game_id: u(v, "game_id"),
        name: s(v, "name"),
        author: v.get("submitted_by").and_then(|a| {
            opt(a, "display_name_portal")
                .or_else(|| opt(a, "username"))
                .filter(|n| !n.is_empty())
        }),
        summary: s(v, "summary"),
        logo_url: v
            .get("logo")
            .and_then(|l| opt(l, "thumb_320x180").or_else(|| opt(l, "original"))),
        url: s(v, "profile_url"),
        downloads: stats.map_or(0, |x| u(x, "downloads_total")),
        subscribers: stats.map_or(0, |x| u(x, "subscribers_total")),
        rating: stats.and_then(|x| opt(x, "ratings_display_text")),
        updated: u(v, "date_updated"),
        added: u(v, "date_live").max(u(v, "date_added")),
        mature: u(v, "maturity_option") != 0,
        tags: v
            .get("tags")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|t| s(t, "name"))
                    .filter(|t| !t.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        has_dependencies: v
            .get("dependencies")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        file: v.get("modfile").filter(|f| u(f, "id") != 0).map(file),
    }
}

fn game(v: &Value) -> Game {
    Game {
        id: u(v, "id"),
        name: s(v, "name"),
        url: opt(v, "profile_url").unwrap_or_else(|| format!("{SITE_URL}/g/{}", s(v, "name_id"))),
        icon_url: v
            .get("icon")
            .and_then(|i| opt(i, "thumb_64x64").or_else(|| opt(i, "original"))),
    }
}

/// A page's records: `data`, and `result_total`.
fn records(v: &Value) -> (u64, Vec<Value>) {
    let data = v
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let total = v
        .get("result_total")
        .and_then(Value::as_u64)
        .unwrap_or(data.len() as u64);
    (total, data)
}

/// The API, through UMM's HTTP client, with the user's key.
pub struct Api<'a> {
    http: &'a dyn Http,
    key: &'a str,
}

impl<'a> Api<'a> {
    pub fn new(http: &'a dyn Http, key: &'a str) -> Self {
        Api { http, key }
    }

    /// `text` with the key taken out.
    fn hide_key(&self, text: &str) -> String {
        if self.key.is_empty() {
            text.to_string()
        } else {
            text.replace(self.key, "<key>")
        }
    }

    /// What mod.io said went wrong: its `error.message`, from an HTTP error's body.
    fn said(e: &NetError) -> Option<String> {
        let body = &e.message[e.message.find('{')?..];
        let v: Value = serde_json::from_str(body).ok()?;
        opt(v.get("error")?, "message")
    }

    fn error(&self, e: NetError, what: &str) -> SourceError {
        let said = Self::said(&e).map(|m| self.hide_key(&m));
        match e.status {
            Some(401) => SourceError::Invalid(format!(
                "mod.io did not accept the API key ({}); check it, or make a new one at {KEY_URL}",
                said.unwrap_or_else(|| "unauthorized".into())
            )),
            Some(403) => SourceError::Invalid(format!(
                "mod.io refused to give UMM the {what}: {}",
                said.unwrap_or_else(|| "forbidden".into())
            )),
            Some(404) => Site::ModIo.not_found(what.to_string()),
            Some(429) => Site::ModIo.rate_limited(),
            _ => SourceError::Network {
                site: Site::ModIo,
                url: self.hide_key(&e.url),
                message: self.hide_key(&e.message),
            },
        }
    }

    /// `GET {base}/{path}` (see [`base`]), the key first in its query; `query` is the rest,
    /// if any.
    fn get(&self, path: &str, query: &str, what: &str) -> Result<Value> {
        let mut url = format!("{}/{path}?api_key={}", base(path), self.key);
        if !query.is_empty() {
            url.push('&');
            url.push_str(query);
        }
        let body = self.http.get(&url).map_err(|e| self.error(e, what))?;
        serde_json::from_slice(&body).map_err(|e| SourceError::Data {
            site: Site::ModIo,
            what: what.to_string(),
            message: e.to_string(),
        })
    }

    /// Checks the key with one small request.
    pub fn check_key(&self) -> Result<()> {
        self.get("games", "_limit=1", "list of games").map(|_| ())
    }

    /// Games whose name matches `name`, best matches first.
    pub fn find_games(&self, name: &str) -> Result<Vec<Game>> {
        let v = self.get(
            "games",
            &format!("_q={}&_limit=20", query_escape(name.trim())),
            "game search",
        )?;
        let (_, data) = records(&v);
        Ok(data.iter().map(game).filter(|g| g.id != 0).collect())
    }

    /// The game with this id.
    pub fn game(&self, game_id: u64) -> Result<Game> {
        let v = self.get(&format!("games/{game_id}"), "", &format!("game {game_id}"))?;
        Ok(game(&v))
    }

    /// A page of the game's mods, in the order asked, those matching the search text when
    /// there is one.
    pub fn mods(&self, game_id: u64, q: &Search) -> Result<ModPage> {
        let per = q.per_page.clamp(1, MAX_PER_PAGE);
        let offset = (q.page.max(1) - 1) * per;
        let mut query = format!("_sort={}&_limit={per}&_offset={offset}", q.sort.key());
        let text = q.text.trim();
        if !text.is_empty() {
            query.push_str(&format!("&_q={}", query_escape(text)));
        }
        let v = self.get(&format!("games/{game_id}/mods"), &query, "mod list")?;
        let (total, data) = records(&v);
        Ok(ModPage {
            total,
            mods: data.iter().map(summary).filter(|m| m.mod_id != 0).collect(),
        })
    }

    /// The game's mods with these ids, as many as mod.io still has (up to 100 a request).
    pub fn mods_by_id(&self, game_id: u64, ids: &[u64]) -> Result<Vec<ModSummary>> {
        let mut out = Vec::new();
        for chunk in ids.chunks(MAX_PER_PAGE as usize) {
            let list = chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let v = self.get(
                &format!("games/{game_id}/mods"),
                &format!("id-in={list}&_limit={MAX_PER_PAGE}"),
                "mod list",
            )?;
            // Only those asked for, whatever the answer holds.
            out.extend(
                records(&v)
                    .1
                    .iter()
                    .map(summary)
                    .filter(|m| chunk.contains(&m.mod_id)),
            );
        }
        Ok(out)
    }

    /// One mod, with its live file.
    pub fn mod_summary(&self, game_id: u64, mod_id: u64) -> Result<ModSummary> {
        let v = self.get(
            &format!("games/{game_id}/mods/{mod_id}"),
            "",
            &format!("mod {mod_id}"),
        )?;
        Ok(summary(&v))
    }

    /// One file of a mod, with a fresh download link.
    pub fn mod_file(&self, game_id: u64, mod_id: u64, file_id: u64) -> Result<ModFile> {
        let v = self.get(
            &format!("games/{game_id}/mods/{mod_id}/files/{file_id}"),
            "",
            &format!("file {file_id} of mod {mod_id}"),
        )?;
        Ok(file(&v))
    }

    /// A mod's page: its description, its files (newest first) and the mods it requires.
    pub fn mod_details(&self, game_id: u64, mod_id: u64) -> Result<ModDetails> {
        let v = self.get(
            &format!("games/{game_id}/mods/{mod_id}"),
            "",
            &format!("mod {mod_id}"),
        )?;
        let summary = summary(&v);
        let text = opt(&v, "description_plaintext")
            .map(|t| t.trim().to_string())
            .unwrap_or_else(|| plain_text(&s(&v, "description")));
        let files_v = self.get(
            &format!("games/{game_id}/mods/{mod_id}/files"),
            &format!("_sort=-date_added&_limit={MAX_PER_PAGE}"),
            &format!("files of mod {mod_id}"),
        )?;
        let mut files: Vec<ModFile> = records(&files_v)
            .1
            .iter()
            .map(file)
            .filter(|f| f.file_id != 0)
            .collect();
        files.sort_by(|a, b| b.added.cmp(&a.added).then(b.file_id.cmp(&a.file_id)));
        let dependencies = if summary.has_dependencies {
            self.dependencies(game_id, mod_id)?
        } else {
            Vec::new()
        };
        Ok(ModDetails {
            summary,
            text,
            files,
            dependencies,
        })
    }

    /// The mods a mod requires, as it names them (not the mods those require).
    pub fn dependencies(&self, game_id: u64, mod_id: u64) -> Result<Vec<Dependency>> {
        let d = self.get(
            &format!("games/{game_id}/mods/{mod_id}/dependencies"),
            "",
            &format!("dependencies of mod {mod_id}"),
        )?;
        Ok(records(&d)
            .1
            .iter()
            .map(|x| Dependency {
                // The older shape names it `mod_id`; the newer is a mod object.
                mod_id: Some(u(x, "mod_id"))
                    .filter(|&n| n != 0)
                    .unwrap_or_else(|| u(x, "id")),
                name: s(x, "name"),
                url: s(x, "profile_url"),
            })
            .filter(|x| x.mod_id != 0)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::FakeHttp;

    const KEY: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn a_games_requests_go_to_its_own_address() {
        assert_eq!(base("games"), API_URL);
        assert_eq!(base("games/14399"), "https://g-14399.modapi.io/v1");
        assert_eq!(
            base("games/14399/mods/7/files"),
            "https://g-14399.modapi.io/v1"
        );
        assert_eq!(base("games/@drg"), API_URL);
    }

    #[test]
    fn keys_are_told_by_their_shape() {
        assert!(key_shape_ok(KEY));
        assert!(!key_shape_ok("short"));
        assert!(!key_shape_ok("0123456789abcdef0123456789abcde&"));
    }

    #[test]
    fn the_key_stays_out_of_errors() {
        let http = FakeHttp::default().with_error(
            &format!("https://g-5.modapi.io/v1/games/5?api_key={KEY}"),
            500,
            format!("oops at https://g-5.modapi.io/v1/games/5?api_key={KEY}"),
        );
        let e = Api::new(&http, KEY).game(5).unwrap_err().to_string();
        assert!(!e.contains(KEY), "{e}");
        assert!(e.contains("<key>"), "{e}");
    }

    #[test]
    fn a_refused_key_says_so() {
        let http = FakeHttp::default().with_error(
            &format!("{API_URL}/games?api_key={KEY}&_limit=1"),
            401,
            r#"{"error":{"code":401,"error_ref":11002,"message":"Invalid credentials."}}"#,
        );
        let e = Api::new(&http, KEY).check_key().unwrap_err().to_string();
        assert!(
            e.contains("did not accept the API key (Invalid credentials.)"),
            "{e}"
        );
    }

    #[test]
    fn files_for_consoles_only_are_told() {
        let f = |p: &str| {
            platform_of(
                &serde_json::json!({"platforms": serde_json::from_str::<Value>(p).unwrap()}),
            )
        };
        assert_eq!(f(r#"[]"#), None);
        assert_eq!(f(r#"[{"platform":"windows","status":1}]"#), None);
        assert_eq!(
            f(r#"[{"platform":"ps5","status":1},{"platform":"xboxseriesx","status":1}]"#),
            Some("PS5, Xbox Series X|S".into())
        );
    }
}
