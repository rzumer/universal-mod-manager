//! Mods from mod.io.
//!
//! Everything goes through mod.io's API with the user's own API key, kept in the data folder
//! (`modio-key`): a game's mods, a mod's files, and the files themselves, which download from
//! the links mod.io gives and are checked against its MD5 checksum. A game is matched to its
//! mod.io game by `[modio] game`, or by its name.
//!
//! A mod's files are its versions: installing another file of an installed mod replaces it,
//! and a newer live file is an update. Archives go through the game's install rules, like an
//! imported archive.

use super::{check_archive, name_key, SiteInstallReport};
use crate::{CoreError, Result, Session};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use umm_deploy::GameLock;
use umm_gamedef::GameDef;
use umm_sources::modio::{key_shape_ok, Api, ModDetails, ModFile, ModPage, ModSummary};
use umm_sources::Site;
use umm_store::fsutil::{write_atomic, IoCtx};
use umm_store::{ImportOptions, ModIoMeta, ModMeta};

pub use umm_sources::modio::{
    Dependency as ModIoDependency, Game as ModIoGameInfo, Search as ModIoSearch, Sort as ModIoSort,
};

/// Where the key is kept, in the data folder.
const KEY_FILE: &str = "modio-key";

/// The game on mod.io a UMM game matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModIoGame {
    pub game_id: u64,
    /// mod.io's name for it and its page, when mod.io could be reached.
    pub name: Option<String>,
    pub url: Option<String>,
    /// Found by name; not yet written into the game's `game.toml`.
    pub guessed: bool,
}

/// One mod in a list, with what is installed of it: `(UMM id, version)`.
#[derive(Debug, Clone)]
pub struct ModIoItem {
    pub summary: ModSummary,
    pub installed: Vec<(String, Option<String>)>,
}

#[derive(Debug, Clone)]
pub struct ModIoPage {
    pub game: ModIoGame,
    pub total: u64,
    pub items: Vec<ModIoItem>,
}

/// A mod's page, with the UMM mod holding it and which file that is: `(file id, UMM id)`;
/// and, for each mod it requires, the UMM mod holding that one.
#[derive(Debug, Clone)]
pub struct ModIoModFiles {
    pub details: ModDetails,
    pub installed: Option<(u64, String)>,
    pub requires_installed: Vec<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModIoUpdateState {
    Current,
    /// A newer live file.
    Newer {
        file_id: u64,
        version: String,
    },
    /// The mod is no longer on mod.io, or has no file.
    Gone,
}

#[derive(Debug, Clone)]
pub struct ModIoUpdate {
    /// The UMM mod.
    pub id: String,
    pub name: String,
    pub mod_id: u64,
    pub file_id: u64,
    pub version: Option<String>,
    pub state: ModIoUpdateState,
}

/// What an install did: the mod's own install, and what became of each mod it requires
/// that was not installed and on in the profile already.
#[derive(Debug, Clone)]
pub struct ModIoInstallReport {
    pub report: SiteInstallReport,
    pub required: Vec<ModIoRequired>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModIoRequired {
    pub name: String,
    /// The UMM mod holding it, when there is one.
    pub id: Option<String>,
    pub outcome: ModIoRequiredOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModIoRequiredOutcome {
    Installed,
    /// Installed already, and now on in the profile.
    TurnedOn,
    /// mod.io no longer has it, or it has no live file.
    Unavailable,
    Failed(String),
}

/// The most mods one install brings in with it.
const MAX_REQUIRED: usize = 100;

/// A file's version: its own, else its name.
fn file_version(file: &ModFile) -> String {
    file.version.clone().unwrap_or_else(|| file.name.clone())
}

impl Session {
    /// The user's mod.io API key, when one is saved.
    pub fn modio_key(&self) -> Option<String> {
        let key = fs::read_to_string(self.data.root().join(KEY_FILE)).ok()?;
        let key = key.trim();
        key_shape_ok(key).then(|| key.to_string())
    }

    /// Saves the user's mod.io API key once mod.io accepts it, or forgets it with `None`.
    pub fn set_modio_key(&self, key: Option<&str>) -> Result<()> {
        let path = self.data.root().join(KEY_FILE);
        let Some(key) = key.map(str::trim) else {
            if path.exists() {
                fs::remove_file(&path).ctx(|| format!("removing {}", path.display()))?;
            }
            return Ok(());
        };
        if !key_shape_ok(key) {
            return Err(CoreError::Invalid(
                "that is not a mod.io API key: it is a string of 32 letters and digits".into(),
            ));
        }
        Api::new(self.http(), key).check_key()?;
        write_atomic(&path, key.as_bytes()).ctx(|| format!("writing {}", path.display()))?;
        Ok(())
    }

    fn require_modio_key(&self) -> Result<String> {
        self.modio_key().ok_or_else(|| {
            CoreError::Invalid("add your mod.io API key first (in the mod.io tab)".into())
        })
    }

    /// mod.io games whose name matches `name`.
    pub fn modio_find_games(&self, name: &str) -> Result<Vec<ModIoGameInfo>> {
        let key = self.require_modio_key()?;
        Ok(Api::new(self.http(), &key).find_games(name)?)
    }

    /// The game's mod.io game: its `[modio] game`, else the mod.io game with the same name.
    /// `None` when neither is known (or mod.io cannot be reached to look the name up).
    pub fn modio_game(&self, id: &str) -> Result<Option<ModIoGame>> {
        let def = self.game_def(id)?;
        let key = self.require_modio_key()?;
        let api = Api::new(self.http(), &key);
        if let Some(g) = &def.modio {
            let info = api.game(g.game).ok();
            return Ok(Some(ModIoGame {
                game_id: g.game,
                name: info.as_ref().map(|i| i.name.clone()),
                url: info.map(|i| i.url),
                guessed: false,
            }));
        }
        let wanted = name_key(&def.name);
        let found = api
            .find_games(&def.name)?
            .into_iter()
            .find(|g| name_key(&g.name) == wanted);
        Ok(found.map(|g| ModIoGame {
            game_id: g.id,
            name: Some(g.name),
            url: Some(g.url),
            guessed: true,
        }))
    }

    fn require_modio_game(&self, id: &str) -> Result<ModIoGame> {
        self.modio_game(id)?
            .ok_or_else(|| CoreError::Invalid("pick this game's mod.io game first".into()))
    }

    /// Sets the game's `[modio] game`, or removes it with `None`.
    pub fn set_modio_game(&self, id: &str, game: Option<u64>) -> Result<GameDef> {
        self.edit_game_file(id, |text, origin| {
            umm_gamedef::edit::set_modio_game(text, origin, game)
        })
    }

    fn modio_mods(&self, id: &str) -> Result<Vec<ModMeta>> {
        Ok(umm_store::list_mods(&self.data.game(id))?
            .into_iter()
            .filter(|m| m.modio.is_some())
            .collect())
    }

    /// A page of the game's mods on mod.io, marked with what is installed. With
    /// `installed_only`, only the mods installed for the game, filtered by name and sorted
    /// here.
    pub fn modio_search(
        &self,
        id: &str,
        q: &ModIoSearch,
        installed_only: bool,
    ) -> Result<ModIoPage> {
        let game = self.require_modio_game(id)?;
        let key = self.require_modio_key()?;
        let api = Api::new(self.http(), &key);
        let installed = self.modio_mods(id)?;
        let ModPage { total, mods } = if installed_only {
            installed_summaries(&api, &game, &installed, q)?
        } else {
            api.mods(game.game_id, q)?
        };
        let items = mods
            .into_iter()
            .map(|s| ModIoItem {
                installed: installed
                    .iter()
                    .filter(|m| m.modio.as_ref().is_some_and(|x| x.mod_id == s.mod_id))
                    .map(|m| (m.id.clone(), m.version.clone()))
                    .collect(),
                summary: s,
            })
            .collect();
        Ok(ModIoPage { game, total, items })
    }

    /// A mod's page, which of its files is installed, and which mods it requires are.
    pub fn modio_files(&self, id: &str, mod_id: u64) -> Result<ModIoModFiles> {
        let game = self.require_modio_game(id)?;
        let key = self.require_modio_key()?;
        let details = Api::new(self.http(), &key).mod_details(game.game_id, mod_id)?;
        let mods = self.modio_mods(id)?;
        let holding = |m: u64| {
            mods.iter()
                .find(|x| x.modio.as_ref().is_some_and(|x| x.mod_id == m))
        };
        let installed =
            holding(mod_id).map(|m| (m.modio.as_ref().expect("found").file_id, m.id.clone()));
        let requires_installed = details
            .dependencies
            .iter()
            .map(|d| holding(d.mod_id).map(|m| m.id.clone()))
            .collect();
        Ok(ModIoModFiles {
            details,
            installed,
            requires_installed,
        })
    }

    /// The UMM mod an install of a file of `s` goes to, and whether it replaces it: the mod
    /// holding a file of it, else a new id from the mod's name.
    fn modio_target(&self, id: &str, s: &ModSummary) -> Result<(String, String, bool)> {
        let mods = umm_store::list_mods(&self.data.game(id))?;
        if let Some(m) = mods
            .iter()
            .find(|m| m.modio.as_ref().is_some_and(|x| x.mod_id == s.mod_id))
        {
            return Ok((m.id.clone(), m.name.clone(), true));
        }
        let base = umm_store::slugify(&s.name);
        let taken = |c: &str| mods.iter().any(|m| m.id == c);
        let new = [base.clone(), format!("{base}-{}", s.mod_id)]
            .into_iter()
            .find(|c| !taken(c))
            .ok_or_else(|| {
                CoreError::Invalid(format!("a mod with the id `{base}` already exists"))
            })?;
        Ok((new, s.name.clone(), false))
    }

    /// Whether files of the mod.io game `game_id` can go into the game now: not while its
    /// mods are deployed, nor when the game is set up for another mod.io game. Returns
    /// whether its `[modio] game` is still unset (and is to be set).
    fn modio_installable(&self, id: &str, game_id: u64) -> Result<bool> {
        let def = self.game_def(id)?;
        let unset = match &def.modio {
            Some(g) if g.game != game_id => {
                return Err(CoreError::Invalid(format!(
                    "{} is set up for mod.io game {}, not {game_id}",
                    def.name, g.game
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
        Ok(unset)
    }

    /// Downloads one file of a mod, checks it against its checksum, and installs it into
    /// `profile`, replacing the mod's file installed before. The mods it requires, and the
    /// mods those require, are installed first with their live file, or turned on in the
    /// profile when installed already. One of them failing is reported, not an error.
    pub fn modio_install(
        &self,
        id: &str,
        mod_id: u64,
        file_id: u64,
        profile: &str,
        progress: &mut dyn FnMut(&str),
    ) -> Result<ModIoInstallReport> {
        let key = self.require_modio_key()?;
        let api = Api::new(self.http(), &key);
        let game = self.require_modio_game(id)?;
        progress("Looking the mod up on mod.io");
        let summary = api.mod_summary(game.game_id, mod_id)?;
        let game_unset = self.modio_installable(id, game.game_id)?;
        let mut game_set = game_unset;
        let required =
            self.modio_install_required(id, &api, &summary, profile, &mut game_set, progress)?;
        let report =
            self.modio_download_install(id, &api, &summary, file_id, profile, game_set, progress)?;
        Ok(ModIoInstallReport {
            report: SiteInstallReport {
                game_set: game_unset,
                ..report
            },
            required,
        })
    }

    /// Installs the mods an installed mod requires that `profile` is missing, and turns on
    /// the ones installed but off, as installing it does.
    pub fn modio_install_requirements(
        &self,
        id: &str,
        mod_id: &str,
        profile: &str,
        progress: &mut dyn FnMut(&str),
    ) -> Result<Vec<ModIoRequired>> {
        let meta = umm_store::load_mod(&self.data.game(id), mod_id)?;
        let x = meta
            .modio
            .as_ref()
            .ok_or_else(|| CoreError::Invalid(format!("{} is not from mod.io", meta.name)))?;
        let key = self.require_modio_key()?;
        let api = Api::new(self.http(), &key);
        progress("Looking the mod up on mod.io");
        let summary = api.mod_summary(x.game_id, x.mod_id)?;
        let mut game_set = self.modio_installable(id, x.game_id)?;
        let required =
            self.modio_install_required(id, &api, &summary, profile, &mut game_set, progress)?;
        // What it requires now, kept.
        if let Ok(d) = api.dependencies(x.game_id, x.mod_id) {
            self.keep_requirements(id, &meta, &super::requires::from_modio(d));
        }
        Ok(required)
    }

    /// The mods `root` requires (and those require) that `profile` does not have on:
    /// installed with their live file, or turned on. `game_set`: the game's `[modio] game`
    /// is still to be set, by the first install.
    fn modio_install_required(
        &self,
        id: &str,
        api: &Api,
        root: &ModSummary,
        profile: &str,
        game_set: &mut bool,
        progress: &mut dyn FnMut(&str),
    ) -> Result<Vec<ModIoRequired>> {
        let (wanted, mut required) = self.modio_required(api, root, progress)?;
        for dep in wanted {
            let holding = self
                .modio_mods(id)?
                .into_iter()
                .find(|m| m.modio.as_ref().is_some_and(|x| x.mod_id == dep.mod_id));
            let (umm_id, outcome) = match holding {
                Some(m) => match self.modio_turn_on(id, &m.id, profile) {
                    Ok(true) => (Some(m.id), ModIoRequiredOutcome::TurnedOn),
                    Ok(false) => continue,
                    Err(e) => (Some(m.id), ModIoRequiredOutcome::Failed(e.to_string())),
                },
                None => match &dep.file {
                    None => (None, ModIoRequiredOutcome::Unavailable),
                    Some(f) => {
                        match self.modio_download_install(
                            id, api, &dep, f.file_id, profile, *game_set, progress,
                        ) {
                            Ok(r) => {
                                *game_set = false;
                                (Some(r.meta.id), ModIoRequiredOutcome::Installed)
                            }
                            Err(e) => (None, ModIoRequiredOutcome::Failed(e.to_string())),
                        }
                    }
                },
            };
            required.push(ModIoRequired {
                name: dep.name,
                id: umm_id,
                outcome,
            });
        }
        Ok(required)
    }

    /// The mods `root` requires, and the mods those require, in the order to install them
    /// (a mod after the mods it requires); and the ones mod.io no longer has.
    fn modio_required(
        &self,
        api: &Api,
        root: &ModSummary,
        progress: &mut dyn FnMut(&str),
    ) -> Result<(Vec<ModSummary>, Vec<ModIoRequired>)> {
        let mut seen = std::collections::HashSet::from([root.mod_id]);
        let mut found: HashMap<u64, ModSummary> = HashMap::new();
        // What each mod requires, by id.
        let mut edges: HashMap<u64, Vec<u64>> = HashMap::new();
        let mut gone = Vec::new();
        let mut next = vec![root.clone()];
        while let Some(m) = next.pop() {
            if !m.has_dependencies {
                continue;
            }
            progress(&format!("Looking up the mods {} requires", m.name));
            for d in api.dependencies(m.game_id, m.mod_id)? {
                edges.entry(m.mod_id).or_default().push(d.mod_id);
                if !seen.insert(d.mod_id) {
                    continue;
                }
                if seen.len() > MAX_REQUIRED {
                    return Err(CoreError::Invalid(format!(
                        "{} requires more than {MAX_REQUIRED} mods; install them one by one",
                        root.name
                    )));
                }
                match api.mod_summary(m.game_id, d.mod_id) {
                    Ok(s) => {
                        found.insert(s.mod_id, s.clone());
                        next.push(s);
                    }
                    Err(umm_sources::SourceError::NotFound { .. }) => gone.push(ModIoRequired {
                        name: if d.name.is_empty() {
                            format!("mod {}", d.mod_id)
                        } else {
                            d.name
                        },
                        id: None,
                        outcome: ModIoRequiredOutcome::Unavailable,
                    }),
                    Err(e) => return Err(e.into()),
                }
            }
        }
        // Each mod after the mods it requires (a loop is cut where it closes).
        fn visit(
            m: u64,
            edges: &HashMap<u64, Vec<u64>>,
            done: &mut std::collections::HashSet<u64>,
            order: &mut Vec<u64>,
        ) {
            if !done.insert(m) {
                return;
            }
            for &d in edges.get(&m).into_iter().flatten() {
                visit(d, edges, done, order);
            }
            order.push(m);
        }
        let mut order = Vec::new();
        visit(root.mod_id, &edges, &mut Default::default(), &mut order);
        let wanted = order.into_iter().filter_map(|m| found.remove(&m)).collect();
        Ok((wanted, gone))
    }

    /// Turns the mod on in `profile`, adding it when it is not in it. Whether it changed.
    fn modio_turn_on(&self, id: &str, umm_id: &str, profile: &str) -> Result<bool> {
        let mut p = umm_store::load_profile(&self.data.game(id), profile)?;
        match p.mods.iter_mut().find(|e| e.id == umm_id) {
            Some(e) if e.enabled => return Ok(false),
            Some(e) => e.enabled = true,
            None => p
                .mods
                .push(umm_store::ProfileEntry::new(umm_id.to_string(), true)),
        }
        self.save_profile(id, &p)?;
        Ok(true)
    }

    /// Downloads one file of a mod and installs it, as [`Self::modio_install`] does without
    /// the mods it requires.
    #[allow(clippy::too_many_arguments)]
    fn modio_download_install(
        &self,
        id: &str,
        api: &Api,
        summary: &ModSummary,
        file_id: u64,
        profile: &str,
        game_set: bool,
        progress: &mut dyn FnMut(&str),
    ) -> Result<SiteInstallReport> {
        // Asked for right before the download: some games' links expire soon.
        let file = api.mod_file(summary.game_id, summary.mod_id, file_id)?;
        if file.download_url.is_empty() {
            return Err(Site::ModIo
                .not_found(format!("download for {}", file.name))
                .into());
        }
        let dir = self.data.game(id).generated_dir().join("modio-download");
        if dir.exists() {
            fs::remove_dir_all(&dir).ctx(|| format!("removing {}", dir.display()))?;
        }
        fs::create_dir_all(&dir).ctx(|| format!("creating {}", dir.display()))?;
        // Keep the archive's name: its extension tells how to unpack it.
        let safe: String = file
            .name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || "._-".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let archive = dir.join(if safe.is_empty() {
            "download.zip".into()
        } else {
            safe
        });
        let result = self.modio_install_from(
            id, api, summary, &file, &archive, profile, game_set, progress,
        );
        let _ = fs::remove_dir_all(&dir);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn modio_install_from(
        &self,
        id: &str,
        api: &Api,
        s: &ModSummary,
        file: &ModFile,
        archive: &Path,
        profile: &str,
        game_set: bool,
        progress: &mut dyn FnMut(&str),
    ) -> Result<SiteInstallReport> {
        let size = Some(file.size).filter(|s| *s > 0);
        self.http()
            .download(
                &file.download_url,
                archive,
                &mut super::download_progress(&file.name, size, progress),
            )
            .map_err(|e| Site::ModIo.net(e))?;
        if !file.md5.is_empty() {
            progress("Checking the download");
            let got = crate::digest::md5_file(archive)?;
            if got != file.md5 {
                return Err(CoreError::Invalid(format!(
                    "the download of {} does not match mod.io's checksum (got {got}, expected {}); try again",
                    file.name, file.md5
                )));
            }
        }
        check_archive(archive, &file.name)?;
        progress("Unpacking");
        let (umm_id, name, replace) = self.modio_target(id, s)?;
        // A help, not a condition: unknown, they are looked up later.
        let requires = if s.has_dependencies {
            api.dependencies(s.game_id, s.mod_id)
                .ok()
                .map(super::requires::from_modio)
        } else {
            Some(Vec::new())
        };
        let version = Some(file_version(file));
        let meta = self.import(
            id,
            archive,
            ImportOptions {
                id: Some(umm_id),
                name: Some(name),
                version: version.clone(),
                source: Some(s.url.clone()).filter(|u| !u.is_empty()),
                unwrap: true,
                modio: Some(ModIoMeta {
                    game_id: s.game_id,
                    mod_id: s.mod_id,
                    file_id: file.file_id,
                    file_name: file.name.clone(),
                    file_added: file.added,
                    version,
                    md5: file.md5.clone(),
                }),
                requires,
                replace,
                ..Default::default()
            },
            profile,
        )?;
        if game_set {
            self.set_modio_game(id, Some(s.game_id))?;
        }
        Ok(SiteInstallReport {
            meta,
            replaced: replace,
            game_set,
        })
    }

    /// Each installed mod.io mod, and whether a newer file of it is live.
    pub fn modio_updates(&self, id: &str) -> Result<Vec<ModIoUpdate>> {
        let installed = self.modio_mods(id)?;
        if installed.is_empty() {
            return Ok(Vec::new());
        }
        let key = self.require_modio_key()?;
        let api = Api::new(self.http(), &key);
        // By game: a game's mods can all come from its own mod.io game only, but its
        // `[modio] game` may have been changed since.
        let mut by_game: std::collections::BTreeMap<u64, Vec<u64>> = Default::default();
        for m in &installed {
            let x = m.modio.as_ref().expect("filtered");
            by_game.entry(x.game_id).or_default().push(x.mod_id);
        }
        let mut live: std::collections::HashMap<(u64, u64), ModSummary> = Default::default();
        for (game_id, mut ids) in by_game {
            ids.sort_unstable();
            ids.dedup();
            for s in api.mods_by_id(game_id, &ids)? {
                live.insert((game_id, s.mod_id), s);
            }
        }
        Ok(installed
            .into_iter()
            .map(|m| {
                let x = m.modio.clone().expect("filtered");
                let state = match live
                    .get(&(x.game_id, x.mod_id))
                    .and_then(|s| s.file.as_ref())
                {
                    None => ModIoUpdateState::Gone,
                    Some(f) if f.file_id != x.file_id && f.added >= x.file_added => {
                        ModIoUpdateState::Newer {
                            file_id: f.file_id,
                            version: file_version(f),
                        }
                    }
                    Some(_) => ModIoUpdateState::Current,
                };
                ModIoUpdate {
                    id: m.id,
                    name: m.name,
                    mod_id: x.mod_id,
                    file_id: x.file_id,
                    version: m.version,
                    state,
                }
            })
            .collect())
    }

    /// The mod.io mod `meta` came from, for its picture and description: `None` when it
    /// is not from mod.io or there is no key.
    pub(crate) fn modio_details_of(&self, meta: &ModMeta) -> Option<Result<ModDetails>> {
        let x = meta.modio.as_ref()?;
        let key = self.modio_key()?;
        Some(
            Api::new(self.http(), &key)
                .mod_details(x.game_id, x.mod_id)
                .map_err(Into::into),
        )
    }
}

/// The installed mod.io mods of this game, as a page: looked up together, filtered by name
/// and sorted here. A mod gone from mod.io still shows, from what UMM stored.
fn installed_summaries(
    api: &Api,
    game: &ModIoGame,
    installed: &[ModMeta],
    q: &ModIoSearch,
) -> Result<ModPage> {
    let mut ids: Vec<u64> = installed
        .iter()
        .filter_map(|m| m.modio.as_ref())
        .filter(|x| x.game_id == game.game_id)
        .map(|x| x.mod_id)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let found = api.mods_by_id(game.game_id, &ids)?;
    let text = q.text.trim().to_lowercase();
    let mut mods: Vec<ModSummary> = ids
        .iter()
        .map(|&mod_id| {
            found
                .iter()
                .find(|s| s.mod_id == mod_id)
                .cloned()
                .unwrap_or_else(|| {
                    let m = installed
                        .iter()
                        .find(|m| m.modio.as_ref().is_some_and(|x| x.mod_id == mod_id))
                        .expect("listed above");
                    ModSummary {
                        mod_id,
                        game_id: game.game_id,
                        name: m.name.clone(),
                        author: None,
                        summary: String::new(),
                        logo_url: None,
                        url: m.source.clone().unwrap_or_default(),
                        downloads: 0,
                        subscribers: 0,
                        rating: None,
                        updated: 0,
                        added: 0,
                        mature: false,
                        tags: Vec::new(),
                        has_dependencies: false,
                        file: None,
                    }
                })
        })
        .filter(|m| text.is_empty() || m.name.to_lowercase().contains(&text))
        .collect();
    match q.sort {
        ModIoSort::Downloads | ModIoSort::Popular | ModIoSort::Rating => {
            mods.sort_by_key(|m| std::cmp::Reverse((m.downloads, m.subscribers)))
        }
        ModIoSort::Updated => mods.sort_by_key(|m| std::cmp::Reverse(m.updated)),
        ModIoSort::Newest => mods.sort_by_key(|m| std::cmp::Reverse(m.added)),
        ModIoSort::Name => mods.sort_by_key(|m| m.name.to_lowercase()),
    }
    Ok(ModPage {
        total: mods.len() as u64,
        mods,
    })
}
