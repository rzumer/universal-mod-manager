//! Mods from Nexus Mods.
//!
//! Browsing needs no account: search, a mod's files, update checks and recognising an
//! archive by its hash all go through Nexus's public GraphQL API. A game is matched to its
//! Nexus game by `[nexus] domain`, or by its name.
//!
//! Downloading happens on the website, as Nexus asks of apps it has not registered: the app
//! opens the file's page in a window of its own and catches the download, or the user
//! downloads in their browser and UMM picks the archive up from the Downloads folder (see
//! `downloads.rs`). Either way the archive is checked by its hash. Downloading through the API
//! needs Nexus's single sign-on, which comes once Nexus registers UMM.
//!
//! Archives have no install rules of their own: they go through the game's, like an imported
//! archive. A newer version of an installed file (same file group on Nexus) replaces it.

use crate::{CoreError, Result, Session};
use std::fs;
use std::io::Read;
use std::path::Path;
use umm_deploy::GameLock;
use umm_gamedef::GameDef;
use umm_sources::nexus::graph::{
    self, Collection, CollectionPage, Graph, ModFile, ModPage, ModSummary,
};
use umm_sources::nexus::{NxmLink, SourceError};
use umm_sources::Site;
use umm_store::fsutil::IoCtx;
use umm_store::{ImportOptions, ModMeta, NexusMeta};

pub use umm_sources::nexus::graph::{Search as NexusSearch, Sort as NexusSort};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The game on Nexus a UMM game matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NexusGame {
    pub domain: String,
    /// Nexus's name and id for it, when Nexus could be reached.
    pub name: Option<String>,
    pub id: Option<u64>,
    pub mod_count: Option<u64>,
    /// Found by name; not yet written into the game's `game.toml`.
    pub guessed: bool,
}

#[derive(Debug, Clone)]
pub struct NexusInstallReport {
    pub meta: ModMeta,
    /// The install replaced an earlier version of this file (an update).
    pub replaced: bool,
    /// The game's `[nexus] domain` was set by this install.
    pub domain_set: bool,
}

/// One mod in search results, with what is installed of it.
#[derive(Debug, Clone)]
pub struct NexusItem {
    pub summary: ModSummary,
    /// UMM ids and versions of its files that are installed.
    pub installed: Vec<(String, Option<String>)>,
}

#[derive(Debug, Clone)]
pub struct NexusPage {
    pub game: NexusGame,
    pub total: u64,
    pub items: Vec<NexusItem>,
}

/// A mod's files, newest current ones first.
#[derive(Debug, Clone)]
pub struct NexusModFiles {
    pub domain: String,
    pub game_id: u64,
    pub summary: ModSummary,
    pub files: Vec<ModFile>,
    /// File ids installed for the game.
    pub installed: Vec<u64>,
    /// Other mods this one needs, as its author listed them.
    pub requirements: Vec<NexusRequirement>,
}

/// A mod another mod needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NexusRequirement {
    pub name: String,
    /// The required mod, when it is on Nexus for the same game.
    pub mod_id: Option<u64>,
    pub notes: Option<String>,
    /// Its page: on Nexus, or elsewhere.
    pub url: Option<String>,
    /// Hosted outside Nexus, or for another game: UMM cannot install it.
    pub elsewhere: bool,
    /// A file of it is installed for the game.
    pub installed: bool,
}

/// Whether an installed Nexus file has a newer version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NexusUpdate {
    /// The mod's id in UMM.
    pub id: String,
    pub name: String,
    pub nexus: NexusMeta,
    pub state: NexusUpdateState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NexusUpdateState {
    Current,
    Newer {
        file_id: u64,
        name: String,
        version: String,
    },
    /// Its author marked it old without a newer version in the same file group.
    Outdated,
    /// No longer listed on Nexus.
    Gone,
}

/// A collection revision, checked against what is installed for the game.
#[derive(Debug, Clone)]
pub struct NexusCollectionCheck {
    pub collection: Collection,
    /// One per file of the collection, in its order.
    pub states: Vec<CollectionFileState>,
}

/// What is installed of a file a collection lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollectionFileState {
    /// That file is installed, as this UMM mod.
    Installed {
        id: String,
    },
    /// Another file of the same mod is installed (another version, mostly), as this UMM mod.
    OtherFile {
        id: String,
        version: Option<String>,
    },
    Missing,
}

impl NexusCollectionCheck {
    pub fn missing(&self) -> usize {
        self.states
            .iter()
            .filter(|s| **s == CollectionFileState::Missing)
            .count()
    }
}

/// The file a downloaded archive was meant to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedFile {
    pub domain: String,
    pub mod_id: u64,
    pub file_id: u64,
}

/// A game name as compared with Nexus's: lower-case letters and digits only.
fn name_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(crate) fn md5_file(path: &Path) -> Result<String> {
    use md5::Digest;
    let mut f = fs::File::open(path).ctx(|| format!("opening {}", path.display()))?;
    let mut h = md5::Md5::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f
            .read(&mut buf)
            .ctx(|| format!("reading {}", path.display()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    use std::fmt::Write;
    let mut hex = String::with_capacity(32);
    for b in h.finalize() {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

impl Session {
    pub(crate) fn graph(&self) -> Graph<'_> {
        Graph::new(self.http(), VERSION)
    }

    /// Nexus games whose name contains `name`.
    pub fn nexus_find_games(&self, name: &str) -> Result<Vec<graph::Game>> {
        Ok(self.graph().find_games(name.trim())?)
    }

    /// The Nexus game with this domain name; looked up once per session.
    fn nexus_game_info(&self, domain: &str) -> Result<graph::Game> {
        let mut cache = self.nexus_games.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(g) = cache.get(domain) {
            return Ok(g.clone());
        }
        let g = self.graph().game(domain)?;
        cache.insert(domain.to_string(), g.clone());
        Ok(g)
    }

    /// The game's Nexus game: its `[nexus] domain`, else the Nexus game with the same name.
    /// `None` when neither is known (or Nexus cannot be reached to look the name up).
    pub fn nexus_game(&self, id: &str) -> Result<Option<NexusGame>> {
        let def = self.game_def(id)?;
        if let Some(n) = &def.nexus {
            let info = self.nexus_game_info(&n.domain).ok();
            return Ok(Some(NexusGame {
                domain: n.domain.clone(),
                name: info.as_ref().map(|g| g.name.clone()),
                id: info.as_ref().map(|g| g.id),
                mod_count: info.and_then(|g| g.mod_count),
                guessed: false,
            }));
        }
        let key = name_key(&def.name);
        let found = self
            .graph()
            .find_games(&def.name)
            .unwrap_or_default()
            .into_iter()
            .find(|g| name_key(&g.name) == key);
        Ok(found.map(|g| {
            self.nexus_games
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(g.domain_name.clone(), g.clone());
            NexusGame {
                domain: g.domain_name,
                name: Some(g.name),
                id: Some(g.id),
                mod_count: g.mod_count,
                guessed: true,
            }
        }))
    }

    fn require_nexus_game(&self, id: &str) -> Result<(String, u64)> {
        let g = self
            .nexus_game(id)?
            .ok_or_else(|| CoreError::Invalid("pick this game's Nexus Mods game first".into()))?;
        let gid = match g.id {
            Some(i) => i,
            None => self.nexus_game_info(&g.domain)?.id,
        };
        Ok((g.domain, gid))
    }

    /// A Nexus file's size in bytes, when Nexus says.
    pub fn nexus_file_size(&self, id: &str, mod_id: u64, file_id: u64) -> Result<Option<u64>> {
        let (_, gid) = self.require_nexus_game(id)?;
        Ok(self
            .graph()
            .files(gid, mod_id)?
            .into_iter()
            .find(|f| f.file_id == file_id)
            .and_then(|f| f.size_in_bytes))
    }

    /// Sets the game's `[nexus] domain`, or removes it with `None`.
    pub fn set_nexus_domain(&self, id: &str, domain: Option<&str>) -> Result<GameDef> {
        self.edit_game_file(id, |text, origin| {
            umm_gamedef::edit::set_nexus_domain(text, origin, domain)
        })
    }

    fn nexus_mods(&self, id: &str) -> Result<Vec<ModMeta>> {
        Ok(umm_store::list_mods(&self.data.game(id))?
            .into_iter()
            .filter(|m| m.nexus.is_some())
            .collect())
    }

    /// A page of the game's mods on Nexus, marked with what is installed.
    /// With `installed_only`, only mods with a file installed for the game, looked up one by
    /// one, filtered by name and sorted here.
    pub fn nexus_search(
        &self,
        id: &str,
        q: &NexusSearch,
        installed_only: bool,
    ) -> Result<NexusPage> {
        let game = self
            .nexus_game(id)?
            .ok_or_else(|| CoreError::Invalid("pick this game's Nexus Mods game first".into()))?;
        let installed = self.nexus_mods(id)?;
        let ModPage { total, mods } = if installed_only {
            self.installed_summaries(&game, &installed, q)?
        } else {
            self.graph().search(&game.domain, q)?
        };
        let items = mods
            .into_iter()
            .map(|s| NexusItem {
                installed: installed
                    .iter()
                    .filter(|m| {
                        m.nexus
                            .as_ref()
                            .is_some_and(|n| n.domain == game.domain && n.mod_id == s.mod_id)
                    })
                    .map(|m| (m.id.clone(), m.version.clone()))
                    .collect(),
                summary: s,
            })
            .collect();
        Ok(NexusPage { game, total, items })
    }

    /// The installed Nexus mods of this game, as a search page.
    fn installed_summaries(
        &self,
        game: &NexusGame,
        installed: &[ModMeta],
        q: &NexusSearch,
    ) -> Result<ModPage> {
        let mut ids: Vec<u64> = installed
            .iter()
            .filter_map(|m| m.nexus.as_ref())
            .filter(|n| n.domain == game.domain)
            .map(|n| n.mod_id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        let gid = match game.id {
            Some(g) => g,
            None => self.nexus_game_info(&game.domain)?.id,
        };
        let g = self.graph();
        let text = q.text.trim().to_lowercase();
        let mut mods: Vec<ModSummary> = ids
            .into_iter()
            .map(|mod_id| {
                // A mod hidden or removed on Nexus still shows, from what UMM stored.
                g.mod_info(gid, mod_id).unwrap_or_else(|_| {
                    let m = installed
                        .iter()
                        .find(|m| m.nexus.as_ref().is_some_and(|n| n.mod_id == mod_id))
                        .expect("listed above");
                    ModSummary {
                        mod_id,
                        name: m.name.clone(),
                        summary: String::new(),
                        author: None,
                        version: m.version.clone().unwrap_or_default(),
                        endorsements: 0,
                        downloads: 0,
                        updated_at: String::new(),
                        category: String::new(),
                        thumbnail_url: None,
                        adult_content: false,
                    }
                })
            })
            .filter(|m| text.is_empty() || m.name.to_lowercase().contains(&text))
            .filter(|m| q.include_adult || !m.adult_content)
            .collect();
        match q.sort {
            NexusSort::Endorsements => mods.sort_by_key(|m| std::cmp::Reverse(m.endorsements)),
            NexusSort::Downloads => mods.sort_by_key(|m| std::cmp::Reverse(m.downloads)),
            NexusSort::Updated => mods.sort_by(|a, b| b.updated_at.cmp(&a.updated_at)),
            NexusSort::Name => mods.sort_by_key(|m| m.name.to_lowercase()),
        }
        let total = mods.len() as u64;
        let mods = mods
            .into_iter()
            .skip(q.offset as usize)
            .take(q.count.max(1) as usize)
            .collect();
        Ok(ModPage { total, mods })
    }

    /// A page of the game's collections on Nexus.
    pub fn nexus_collections(
        &self,
        id: &str,
        q: &NexusSearch,
    ) -> Result<(NexusGame, CollectionPage)> {
        let game = self
            .nexus_game(id)?
            .ok_or_else(|| CoreError::Invalid("pick this game's Nexus Mods game first".into()))?;
        let page = self.graph().collections(&game.domain, q)?;
        Ok((game, page))
    }

    /// A collection revision (`None`: its latest), with what is installed of each file.
    /// A collection for another Nexus game is refused.
    pub fn nexus_collection(
        &self,
        id: &str,
        slug: &str,
        revision: Option<u64>,
    ) -> Result<NexusCollectionCheck> {
        let game = self
            .nexus_game(id)?
            .ok_or_else(|| CoreError::Invalid("pick this game's Nexus Mods game first".into()))?;
        let collection = self.graph().collection(slug, revision)?;
        if collection.domain != game.domain {
            return Err(CoreError::Invalid(format!(
                "this collection is for nexusmods.com/{}, and this game is nexusmods.com/{}",
                collection.domain, game.domain
            )));
        }
        let installed = self.nexus_mods(id)?;
        let ours: Vec<(&ModMeta, &NexusMeta)> = installed
            .iter()
            .filter_map(|m| Some((m, m.nexus.as_ref()?)))
            .filter(|(_, n)| n.domain == game.domain)
            .collect();
        // An installed file stands for at most one file of the collection: the one it is, else
        // a file of the same mod of the same name, else a required one (an optional file is
        // rarely another version of the mod's main file).
        let listed: std::collections::HashSet<u64> =
            collection.files.iter().map(|f| f.file_id).collect();
        let mut spare: Vec<(&ModMeta, &NexusMeta)> = ours
            .iter()
            .copied()
            .filter(|(_, n)| !listed.contains(&n.file_id))
            .collect();
        let states = collection
            .files
            .iter()
            .map(|f| {
                if let Some((m, _)) = ours.iter().find(|(_, n)| n.file_id == f.file_id) {
                    return CollectionFileState::Installed { id: m.id.clone() };
                }
                let at = spare
                    .iter()
                    .position(|(_, n)| n.mod_id == f.mod_id && n.file_name == f.file_name)
                    .or_else(|| {
                        (!f.optional)
                            .then(|| spare.iter().position(|(_, n)| n.mod_id == f.mod_id))
                            .flatten()
                    });
                match at {
                    Some(i) => {
                        let (m, n) = spare.remove(i);
                        CollectionFileState::OtherFile {
                            id: m.id.clone(),
                            version: n.version.clone().or_else(|| m.version.clone()),
                        }
                    }
                    None => CollectionFileState::Missing,
                }
            })
            .collect();
        Ok(NexusCollectionCheck { collection, states })
    }

    /// A mod's files (current ones first, newest first, then old ones) and the mods it needs.
    pub fn nexus_files(&self, id: &str, mod_id: u64) -> Result<NexusModFiles> {
        let (domain, game_id) = self.require_nexus_game(id)?;
        let mut f = self.nexus_files_in(id, &domain, game_id, mod_id)?;
        let installed: Vec<u64> = self
            .nexus_mods(id)?
            .into_iter()
            .filter_map(|m| m.nexus)
            .filter(|n| n.domain == domain)
            .map(|n| n.mod_id)
            .collect();
        // Requirements are a help, not a condition: without them, the files still show.
        f.requirements = self
            .graph()
            .requirements(game_id, mod_id)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|r| {
                // Authors often list a Nexus mod as an "external" requirement with a link to
                // its page: a mod of this game all the same.
                let here = r
                    .mod_id
                    .filter(|_| r.game_id.is_none_or(|g| g == game_id))
                    .or_else(|| {
                        r.url
                            .as_deref()
                            .and_then(umm_sources::nexus::parse_mod_url)
                            .filter(|(d, _)| d.eq_ignore_ascii_case(&domain))
                            .map(|(_, m)| m)
                    });
                (here != Some(mod_id)).then_some((r, here))
            })
            .map(|(r, here)| NexusRequirement {
                url: match here {
                    Some(m) => Some(umm_sources::nexus::mod_url(&domain, m)),
                    None => r
                        .url
                        .filter(|u| u.starts_with("https://") || u.starts_with("http://")),
                },
                installed: here.is_some_and(|m| installed.contains(&m)),
                elsewhere: here.is_none(),
                mod_id: here,
                name: r.name,
                notes: r.notes,
            })
            .collect();
        Ok(f)
    }

    fn nexus_files_in(
        &self,
        id: &str,
        domain: &str,
        game_id: u64,
        mod_id: u64,
    ) -> Result<NexusModFiles> {
        let g = self.graph();
        let summary = g.mod_info(game_id, mod_id)?;
        let mut files = g.files(game_id, mod_id)?;
        files.sort_by_key(|f| (f.is_old(), std::cmp::Reverse(f.date)));
        let installed = self
            .nexus_mods(id)?
            .into_iter()
            .filter_map(|m| m.nexus)
            .filter(|n| n.domain == domain && n.mod_id == mod_id)
            .map(|n| n.file_id)
            .collect();
        Ok(NexusModFiles {
            domain: domain.to_string(),
            game_id,
            summary,
            files,
            installed,
            requirements: Vec::new(),
        })
    }

    /// Where a free account downloads a file: its page on the website, with the download
    /// opened.
    pub fn nexus_download_page(domain: &str, mod_id: u64, file_id: u64) -> String {
        format!(
            "{}?tab=files&file_id={file_id}",
            umm_sources::nexus::mod_url(domain, mod_id)
        )
    }

    /// The UMM mod an install of `file` goes to, and whether it replaces it: the mod that
    /// holds an earlier version of this file (same file group), else a new id from the
    /// mod's name.
    fn nexus_target(
        &self,
        id: &str,
        domain: &str,
        mod_name: &str,
        mod_id: u64,
        file: &ModFile,
        files: &[ModFile],
    ) -> Result<(String, String, bool)> {
        let mods = umm_store::list_mods(&self.data.game(id))?;
        let group_of = |fid: u64| {
            files
                .iter()
                .find(|f| f.file_id == fid)
                .and_then(|f| f.group_id)
        };
        for m in &mods {
            let Some(n) = &m.nexus else { continue };
            if n.domain != domain || n.mod_id != mod_id {
                continue;
            }
            let same_group = file.group_id.is_some() && group_of(n.file_id) == file.group_id;
            if n.file_id == file.file_id || same_group {
                return Ok((m.id.clone(), m.name.clone(), true));
            }
        }
        // The mod's main file, in any of its versions (an old one is no longer MAIN itself).
        let main_group = file.group_id.is_some()
            && files
                .iter()
                .any(|f| f.group_id == file.group_id && f.category == "MAIN");
        let main =
            file.category == "MAIN" || main_group || file.name.eq_ignore_ascii_case(mod_name);
        let name = if main {
            mod_name.to_string()
        } else {
            format!("{mod_name} - {}", file.name)
        };
        let base = umm_store::slugify(&name);
        let taken = |c: &str| mods.iter().any(|m| m.id == c);
        let id = [
            base.clone(),
            format!("{base}-{mod_id}"),
            format!("{base}-{mod_id}-{}", file.file_id),
        ]
        .into_iter()
        .find(|c| !taken(c))
        .ok_or_else(|| CoreError::Invalid(format!("a mod with the id `{base}` already exists")))?;
        Ok((id, name, false))
    }

    fn check_installable(&self, id: &str, domain: &str) -> Result<bool> {
        let def = self.game_def(id)?;
        let domain_set = match &def.nexus {
            Some(n) if n.domain != domain => {
                return Err(CoreError::Invalid(format!(
                    "{} is set up for the Nexus Mods game `{}`, not `{domain}`",
                    def.name, n.domain
                )))
            }
            Some(_) => false,
            None => true,
        };
        let game = self.data.game(id);
        game.ensure()?;
        let _lock = GameLock::acquire(&game)?;
        if game.journal_path().exists() {
            return Err(CoreError::Deployed(id.into()));
        }
        Ok(domain_set)
    }

    /// Stores an archive as a file of a Nexus mod and adds it to `profile`.
    #[allow(clippy::too_many_arguments)]
    fn import_nexus_archive(
        &self,
        id: &str,
        archive: &Path,
        domain: &str,
        game_id: u64,
        mod_name: &str,
        mod_id: u64,
        file: &ModFile,
        files: &[ModFile],
        profile: &str,
        domain_set: bool,
    ) -> Result<NexusInstallReport> {
        if umm_store::archive_kind(archive).is_none() {
            return Err(CoreError::Invalid(format!(
                "{} is not an archive UMM can open (.zip, .7z or .rar)",
                archive.display()
            )));
        }
        let (umm_id, name, replace) =
            self.nexus_target(id, domain, mod_name, mod_id, file, files)?;
        let meta = self.import(
            id,
            archive,
            ImportOptions {
                id: Some(umm_id),
                name: Some(name),
                version: Some(file.version.clone()).filter(|v| !v.is_empty()),
                source: Some(umm_sources::nexus::mod_url(domain, mod_id)),
                unwrap: true,
                nexus: Some(NexusMeta {
                    domain: domain.to_string(),
                    game_id: Some(game_id),
                    mod_id,
                    file_id: file.file_id,
                    file_name: file.name.clone(),
                    version: Some(file.version.clone()).filter(|v| !v.is_empty()),
                    category: Some(file.category.clone()),
                }),
                replace,
                ..Default::default()
            },
            profile,
        )?;
        if domain_set {
            self.set_nexus_domain(id, Some(domain))?;
        }
        Ok(NexusInstallReport {
            meta,
            replaced: replace,
            domain_set,
        })
    }

    /// Installs an archive the user downloaded from Nexus. The archive is recognised by its
    /// hash; `expected` is the file they set out to download, used when Nexus does not know
    /// the hash only if `trust` is set (the user confirmed it). The archive itself is left
    /// where it is.
    pub fn nexus_install_download(
        &self,
        id: &str,
        archive: &Path,
        expected: Option<&ExpectedFile>,
        trust: bool,
        profile: &str,
        progress: &mut dyn FnMut(&str),
    ) -> Result<NexusInstallReport> {
        progress("Checking the file with Nexus Mods");
        let md5 = md5_file(archive)?;
        let hits = self.graph().by_hash(&md5).unwrap_or_default();
        let def = self.game_def(id)?;
        let wanted_domain = expected
            .map(|e| e.domain.clone())
            .or_else(|| def.nexus.as_ref().map(|n| n.domain.clone()));
        let hit = hits
            .iter()
            .find(|h| expected.is_some_and(|e| h.mod_id == e.mod_id && h.file.file_id == e.file_id))
            .or_else(|| {
                hits.iter()
                    .find(|h| expected.is_some_and(|e| h.mod_id == e.mod_id))
            })
            .or_else(|| {
                hits.iter()
                    .find(|h| Some(&h.domain) == wanted_domain.as_ref())
            })
            .or_else(|| hits.first());
        let (domain, game_id, mod_id, file_id) = match (hit, expected) {
            // Another mod's file: not the download awaited, whatever the user says.
            (Some(h), Some(e)) if h.mod_id != e.mod_id || h.domain != e.domain => {
                return Err(CoreError::NexusOtherMod(h.mod_name.clone()))
            }
            (Some(h), _) => (h.domain.clone(), h.game_id, h.mod_id, h.file.file_id),
            (None, Some(e)) if trust => {
                let gid = self.nexus_game_info(&e.domain)?.id;
                (e.domain.clone(), gid, e.mod_id, e.file_id)
            }
            (None, Some(_)) => return Err(CoreError::NexusUnrecognised),
            (None, None) => {
                return Err(CoreError::Invalid(format!(
                    "Nexus Mods does not know {}; import it as an ordinary archive instead",
                    archive.display()
                )))
            }
        };
        let domain_set = self.check_installable(id, &domain)?;
        let mf = self.nexus_files_in(id, &domain, game_id, mod_id)?;
        let file = mf
            .files
            .iter()
            .find(|f| f.file_id == file_id)
            .cloned()
            .ok_or_else(|| Site::Nexus.not_found(format!("file {file_id} of mod {mod_id}")))?;
        progress("Unpacking");
        self.import_nexus_archive(
            id,
            archive,
            &domain,
            game_id,
            &mf.summary.name,
            mod_id,
            &file,
            &mf.files,
            profile,
            domain_set,
        )
    }

    /// Games a Nexus game's files can go into: `(id, name, matches)`, where `matches` means
    /// the game is that Nexus game (set, or by name). Games set to another Nexus game are
    /// left out; the matching ones come first.
    pub fn nexus_link_games(&self, domain: &str) -> Result<Vec<(String, String, bool)>> {
        let mut out = Vec::new();
        for st in self.status()? {
            match self.nexus_game(&st.def.id).ok().flatten() {
                Some(g) if g.domain == domain => out.push((st.def.id, st.def.name, true)),
                Some(g) if !g.guessed => {}
                _ => out.push((st.def.id, st.def.name, false)),
            }
        }
        out.sort_by_key(|(_, _, m)| !*m);
        Ok(out)
    }

    /// The mod's name and the file an `nxm://` link names, for showing before installing.
    pub fn nexus_link_info(&self, link: &NxmLink) -> Result<(String, Option<ModFile>)> {
        let gid = self.nexus_game_info(&link.domain)?.id;
        let g = self.graph();
        let name = g.mod_info(gid, link.mod_id)?.name;
        let file = g
            .files(gid, link.mod_id)?
            .into_iter()
            .find(|f| f.file_id == link.file_id);
        Ok((name, file))
    }

    /// Whether each Nexus file installed for the game has a newer version in its file group.
    /// One request per Nexus mod.
    pub fn nexus_updates(&self, id: &str) -> Result<Vec<NexusUpdate>> {
        let mut lists: std::collections::HashMap<(String, u64), Vec<ModFile>> = Default::default();
        let mut out = Vec::new();
        for m in self.nexus_mods(id)? {
            let n = m.nexus.clone().expect("filtered");
            let key = (n.domain.clone(), n.mod_id);
            if !lists.contains_key(&key) {
                let game_id = match n.game_id {
                    Some(g) => g,
                    None => self.nexus_game_info(&n.domain)?.id,
                };
                let files = match self.graph().files(game_id, n.mod_id) {
                    Ok(f) => f,
                    // A removed or hidden mod has no files to compare.
                    Err(SourceError::NotFound { .. } | SourceError::Data { .. }) => Vec::new(),
                    Err(e) => return Err(e.into()),
                };
                lists.insert(key.clone(), files);
            }
            let files = &lists[&key];
            let state = match graph::newer_in_group(files, n.file_id) {
                Some(f) => NexusUpdateState::Newer {
                    file_id: f.file_id,
                    name: f.name.clone(),
                    version: f.version.clone(),
                },
                None => match files.iter().find(|f| f.file_id == n.file_id) {
                    None => NexusUpdateState::Gone,
                    Some(f) if f.is_old() => NexusUpdateState::Outdated,
                    Some(_) => NexusUpdateState::Current,
                },
            };
            out.push(NexusUpdate {
                id: m.id,
                name: m.name,
                nexus: n,
                state,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_names_compare_loosely() {
        assert_eq!(
            name_key("Dead Island Definitive Edition"),
            name_key("dead-island definitive edition")
        );
        assert_eq!(name_key("Baldur's Gate 3"), "baldursgate3");
        assert_ne!(name_key("Skyrim"), name_key("Skyrim Special Edition"));
    }

    #[test]
    fn hashes_files() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("a.zip");
        fs::write(&p, "abc").unwrap();
        assert_eq!(md5_file(&p).unwrap(), "900150983cd24fb0d6963f7d28e17f72");
    }
}
