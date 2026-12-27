//! `Session`: the one API the CLI and the Tauri app both call.

mod changes;
mod config;
mod digest;
mod doctor;
mod fomod;
mod frosty;
mod games;
mod icons;
mod launch;
mod loaders;
mod manual;
mod patching;
mod placement;
mod runtime;
mod settings;
mod setup;
mod sources;
mod steam;
pub mod subscriptions;
mod tools;
pub mod update;
mod zipmods;

// Used by path from outside: `umm_core::workshop::...`, `umm_core::vcdiff::...`.
pub use patching::vcdiff;
use patching::{godotml, patcher, weidu};
use sources::ts;
pub use sources::workshop;

pub use config::{ConfigChange, ConfigEntry, ConfigFile, ConfigSection, ConfigView};
pub use doctor::{Finding, Fix, Level};
pub use fomod::{FomodGroupView, FomodOptionView, FomodStepView, FomodView};
pub use frosty::{is_fbmod, read_fbmod, FbmodHeader, FROSTY_EXE};
pub use games::plugins::{IniPreview, PluginEntry, PluginList};
pub use launch::{HelperStart, LaunchEvent, LaunchOutcome};
pub use manual::{store_exe, FolderDetails, FolderInfo, StoreCandidate, StoreListed};
pub use patching::delta::{is_delta_patch, is_resource_patch};
pub use patching::godotml::{
    setup_cache as godotml_setup_cache, SetupRunner, SETUP_ARGS as GODOTML_SETUP_ARGS,
    SETUP_OWNER as GODOTML_SETUP_OWNER,
};
pub use patching::patcher::{is_patcher_exe, patcher_of, PatchState, PatchedFile, PatcherStatus};
pub use patching::weidu::{
    is_weidu_setup, weidu_setup_of, WeiduChoice, WeiduState, WeiduStatus, WEIDU_SCRATCH,
};
pub use placement::{PlacedFile, PlacementView};
pub use runtime::SyncReport;
pub use setup::LoaderChoice;
pub use sources::about::{ModAbout, Requirement as ModRequirement, SiteMod, SiteTime, TextFormat};
pub use sources::downloads::{downloads_dir, DownloadWatch};
pub use sources::gamebanana::{
    GbGame, GbGameInfo, GbItem, GbModFiles, GbPage, GbSearch, GbSort, GbUpdate, GbUpdateState,
};
pub use sources::link::{
    parse_link, system_registry, InstallLink, LinkHandler, SchemeRegistry, LINK_SCHEME,
    LINK_SCHEMES, NXM_SCHEME,
};
pub use sources::modio::{
    ModIoDependency, ModIoGame, ModIoGameInfo, ModIoInstallReport, ModIoItem, ModIoModFiles,
    ModIoPage, ModIoRequired, ModIoRequiredOutcome, ModIoSearch, ModIoSort, ModIoUpdate,
    ModIoUpdateState,
};
pub use sources::nexus::{
    CollectionFileState, ExpectedFile, NexusCollectionCheck, NexusGame, NexusItem, NexusModFiles,
    NexusPage, NexusRequirement, NexusSearch, NexusSort, NexusUpdate, NexusUpdateState,
};
pub use sources::requires::{RequirementIssue, SiteKind};
pub use sources::share::{ProfileExport, ProfileImport};
pub use sources::ts::{
    package_mod_id, DepIssue, DepProblem, InstalledPackage, PinConflict, PinConflictChoice,
    TsDependency, TsInstallReport, TsItem, TsListing, TsLookup, TsPackageDeps, TsPage, TsQuery,
    TsSort, TsVersionChoice,
};
pub use sources::SiteInstallReport;
pub use steam::{
    Draft, Engine, Note, SteamApp, SteamCandidate, SteamList, SteamListed, SteamListing,
};
pub use tools::{Tool, ToolOffer};
pub use umm_deploy::{
    Conflict, DeployError, Faults, Journal, Method as DeployMethod, Op as DeployOp, Plan,
    RevertReport, Skipped,
};
pub use umm_fomod::{
    Choice as FomodChoice, GroupKind as FomodGroupKind, PluginType as FomodOptionKind,
};
pub use umm_gamedef::PluginListFormat;
pub use umm_gamedef::{CompiledDef, FoundVia, GameDef, GameDefError};
pub use umm_launch::catch_interrupts;
pub use umm_launch::Relaunch;
pub use umm_sources::gamebanana::{ModDetails as GbModDetails, ModFile as GbModFile};
pub use umm_sources::modio::{ModDetails as ModIoModDetails, ModFile as ModIoModFile};
pub use umm_sources::nexus::graph::{
    Game as NexusGameInfo, ModFile as NexusModFile, ModSummary as NexusModSummary,
};
pub use umm_sources::nexus::NxmLink;
pub use umm_sources::thunderstore::index::Package;
pub use umm_store::fsutil::unique_suffix;
pub use umm_store::{
    name_archive, DataDir, GameDir, ImportOptions, Layout as ModLayout, ModMeta, Placement,
    Profile, ProfileEntry, StoreError, Verify, DEFAULT_PROFILE, WORKSHOP_PREFIX,
};

pub use umm_gamedef::{LoaderSetup, SET_BY_HAND};
pub use umm_sources::net::{Http, UreqHttp};
pub use umm_sources::thunderstore::Ecosystem;
pub use umm_sources::{Site, SourceError};

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use umm_deploy::{build_plan, revert, GameLock};
use umm_gamedef::detect_install;
use umm_store::fsutil::IoCtx;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("no game definition with id \"{0}\"")]
    UnknownGame(String),
    #[error("\"{0}\" is not installed, or its folder was not found; set the game's folder")]
    NotInstalled(String),
    #[error("mods are deployed for \"{0}\"; revert first")]
    Deployed(String),
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Def(#[from] GameDefError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Deploy(#[from] DeployError),
    #[error("\"{0}\" is running; close it first (UMM never changes files a running game uses)")]
    GameRunning(String),
    #[error("the game definition for \"{0}\" has no [launch] section")]
    NoLaunch(String),
    #[error(transparent)]
    Launch(#[from] umm_launch::LaunchError),
    /// From a site UMM gets mods from (Thunderstore, Nexus Mods, GameBanana, mod.io).
    #[error(transparent)]
    Source(#[from] SourceError),
    /// A downloaded archive Nexus does not know by its hash (re-packed, or not from there).
    #[error("Nexus Mods does not recognise this file, so UMM cannot tell which download it is")]
    NexusUnrecognised,
    /// A downloaded archive Nexus knows as a file of another mod than the one awaited (another
    /// download that landed in the Downloads folder meanwhile).
    #[error("this file is {0} on Nexus Mods, not the one being downloaded")]
    NexusOtherMod(String),
    /// Mods' delta patches for the same game file, each made for the original: UMM cannot
    /// use them together, so nothing deploys until one is disabled.
    #[error("{0}")]
    PatchClash(String),
    /// Pinned packages older than other packages of the profile need: the user chooses to
    /// downgrade those, or remove the pins.
    #[error("{}", crate::sources::ts::describe_conflicts(.0))]
    PinConflicts(Vec<crate::sources::ts::PinConflict>),
}

impl From<umm_gamedef::RelPathError> for CoreError {
    fn from(e: umm_gamedef::RelPathError) -> Self {
        CoreError::Store(e.into())
    }
}

impl From<umm_store::IoError> for CoreError {
    fn from(e: umm_store::IoError) -> Self {
        CoreError::Store(e.into())
    }
}

impl CoreError {
    pub fn is_injected_crash(&self) -> bool {
        matches!(self, CoreError::Deploy(DeployError::InjectedCrash(_)))
    }
}

pub type Result<T, E = CoreError> = std::result::Result<T, E>;

#[derive(Debug, Clone)]
pub struct GameStatus {
    pub def: GameDef,
    pub install: Option<PathBuf>,
    pub found_via: Option<umm_gamedef::FoundVia>,
    pub deployed: bool,
    /// One of its processes is running.
    pub running: bool,
    /// The mods its `Default` profile has on (see [`Self::profile_mod_counts`]).
    pub mod_count: usize,
    /// The mods each of its profiles has on, by profile: its enabled mods, and the Workshop
    /// items it has on (for a game that loads every subscribed item, the user's subscriptions
    /// it does not turn off).
    pub profile_mod_counts: std::collections::BTreeMap<String, usize>,
}

/// A Thunderstore package zip imported by hand, laid out for its game.
struct LocalPackage {
    files: umm_sources::thunderstore::layout::Files,
    zip: zip::ZipArchive<std::io::BufReader<fs::File>>,
    manifest: umm_sources::thunderstore::layout::Manifest,
    package_files: std::collections::BTreeMap<String, Vec<u8>>,
}

pub struct Session {
    data: DataDir,
    http: Arc<dyn Http>,
    ecosystem: Mutex<Option<Arc<Ecosystem>>>,
    ts: Mutex<ts::TsCache>,
    /// Nexus games looked up by domain name.
    nexus_games: Mutex<std::collections::HashMap<String, umm_sources::nexus::graph::Game>>,
    /// Whether a delta patch fits a file, by the patch's hash and the file's state.
    delta_fits: Mutex<std::collections::HashMap<String, Option<bool>>>,
    /// Runs the Godot Mod Loader's setup; `None` for the real thing.
    godotml_runner: Mutex<Option<godotml::SetupRunner>>,
    /// How long a launch waits for a game that exited soon after starting to start again.
    relaunch: umm_launch::Relaunch,
    /// How Workshop subscription requests are spaced (see [`subscriptions`]).
    pacing: subscriptions::Pacing,
    /// How long a launch waits for Steam to download Workshop items it subscribed to.
    download_wait: subscriptions::DownloadWait,
}

impl Session {
    /// Opens the data folder (the default one with `None`), with real network access.
    pub fn open(root: Option<PathBuf>) -> Result<Self> {
        Self::open_with(root, Arc::new(UreqHttp::default()))
    }

    /// Like [`Session::open`], with the given network access (tests pass a fake).
    pub fn open_with(root: Option<PathBuf>, http: Arc<dyn Http>) -> Result<Self> {
        games::register();
        Ok(Self {
            data: DataDir::open(match root {
                Some(r) => r,
                None => DataDir::locate()?,
            })?,
            http,
            ecosystem: Mutex::new(None),
            ts: Mutex::new(ts::TsCache::new()),
            nexus_games: Mutex::new(Default::default()),
            delta_fits: Mutex::new(Default::default()),
            godotml_runner: Mutex::new(None),
            relaunch: umm_launch::Relaunch::default(),
            pacing: subscriptions::Pacing::default(),
            download_wait: subscriptions::DownloadWait::default(),
        })
    }

    /// With another wait for a game that exits soon after starting to start again (tests
    /// shorten it: their stand-in game exits at once).
    pub fn with_relaunch(mut self, relaunch: umm_launch::Relaunch) -> Self {
        self.relaunch = relaunch;
        self
    }

    /// With other spacing for Workshop subscription requests (tests send theirs at once).
    pub fn with_pacing(mut self, pacing: subscriptions::Pacing) -> Self {
        self.pacing = pacing;
        self
    }

    /// With another wait for Steam's Workshop downloads (tests shorten it).
    pub fn with_download_wait(mut self, wait: subscriptions::DownloadWait) -> Self {
        self.download_wait = wait;
        self
    }

    pub(crate) fn http(&self) -> &dyn Http {
        self.http.as_ref()
    }

    /// Folder for downloaded Thunderstore data.
    pub fn thunderstore_dir(&self) -> PathBuf {
        self.data.root().join("thunderstore")
    }

    /// Thunderstore's list of games and loaders: cached for a week, downloaded when missing or
    /// when `refresh` is set, and the cached copy used when the network fails.
    pub fn ecosystem(&self, refresh: bool) -> Result<Arc<Ecosystem>> {
        let mut slot = self.ecosystem.lock().unwrap_or_else(|e| e.into_inner());
        if let (Some(e), false) = (slot.as_ref(), refresh) {
            return Ok(e.clone());
        }
        let file = self.thunderstore_dir().join("ecosystem.json");
        let (eco, _) = umm_sources::thunderstore::ecosystem::load(self.http(), &file, refresh)?;
        let eco = Arc::new(eco);
        *slot = Some(eco.clone());
        Ok(eco)
    }

    pub fn data(&self) -> &DataDir {
        &self.data
    }

    /// Moves the data folder to `to` (or a `umm` folder in it, when it has files), for the next
    /// start of UMM: this session keeps the old paths, so it should end right after. Refused
    /// while mods are deployed, since the game folder holds links to the stored files, and
    /// when `UMM_DATA` names the folder. Returns the new place.
    pub fn move_data(&self, to: &Path) -> Result<PathBuf> {
        if std::env::var_os("UMM_DATA").is_some() {
            return Err(CoreError::Invalid(
                "UMM_DATA sets the data folder; change it there instead".into(),
            ));
        }
        // Where it went is recorded for the data folder UMM opens by default, not another one.
        if !same_file::is_same_file(DataDir::locate()?, self.data.root()).unwrap_or(false) {
            return Err(CoreError::Invalid(
                "only the data folder UMM opens by default can be moved".into(),
            ));
        }
        if let Some(g) = self.deployed_game() {
            return Err(CoreError::Deployed(g));
        }
        Ok(umm_store::relocate(
            self.data.root(),
            to,
            &DataDir::usual_root(),
        )?)
    }

    pub fn game_dir(&self, id: &str) -> GameDir {
        self.data.game(id)
    }

    /// Every game's definition (`games/<id>/game.toml`), plus one error per invalid file.
    pub fn defs(&self) -> (Vec<GameDef>, Vec<GameDefError>) {
        GameDef::load_games(&self.data.games_dir())
    }

    /// The game's definition, as its `game.toml` says.
    pub fn game_def(&self, id: &str) -> Result<GameDef> {
        let game = self.data.game(id);
        if !umm_gamedef::is_valid_id(id) || !game.def_path().is_file() {
            return Err(CoreError::UnknownGame(id.into()));
        }
        Ok(GameDef::load_game(game.root())?)
    }

    pub fn def(&self, id: &str) -> Result<CompiledDef> {
        Ok(self.game_def(id)?.compile()?)
    }

    /// Writes a new game's `game.toml`. Refuses to replace one.
    pub(crate) fn create_game_file(&self, id: &str, text: &str) -> Result<PathBuf> {
        use std::io::Write;
        let game = self.data.game(id);
        fs::create_dir_all(game.root()).ctx(|| format!("creating {}", game.root().display()))?;
        let path = game.def_path();
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .ctx(|| format!("creating {}", path.display()))?;
        f.write_all(text.as_bytes())
            .ctx(|| format!("writing {}", path.display()))?;
        Ok(path)
    }

    /// Rewrites the game's `game.toml` with `change`, refusing a result that no longer loads.
    pub(crate) fn edit_game_file(
        &self,
        id: &str,
        change: impl FnOnce(&str, &Path) -> Result<String, GameDefError>,
    ) -> Result<GameDef> {
        let path = self.data.game(id).def_path();
        let text = fs::read_to_string(&path).ctx(|| format!("reading {}", path.display()))?;
        let new = change(&text, &path)?;
        let def = GameDef::parse_game(&new, &path, id)?;
        umm_store::fsutil::write_atomic(&path, new.as_bytes())
            .ctx(|| format!("writing {}", path.display()))?;
        Ok(def)
    }

    /// `[detect] path` if set and still there, otherwise detection.
    pub fn install_path(&self, def: &GameDef) -> Result<Option<(PathBuf, umm_gamedef::FoundVia)>> {
        Ok(detect_install(def).map(|d| (d.path, d.via)))
    }

    /// What the game's path variables stand for: for a Steam game run through Proton, the
    /// Windows folders in its prefix; otherwise the system's own.
    pub fn path_vars(&self, def: &GameDef) -> umm_gamedef::PathVars {
        let Some(app) = def.detect.steam_app_id else {
            return umm_gamedef::PathVars::default();
        };
        let install = self.install_path(def).ok().flatten().map(|(p, _)| p);
        umm_gamedef::detect::proton_user(app, install.as_deref())
            .map(umm_gamedef::PathVars::in_prefix)
            .unwrap_or_default()
    }

    fn require_install(&self, def: &GameDef) -> Result<PathBuf> {
        match self.install_path(def)? {
            Some((p, _)) if p.is_dir() => Ok(p),
            _ => Err(CoreError::NotInstalled(def.id.clone())),
        }
    }

    /// Every game's status. The running processes are listed once for all of them.
    pub fn status(&self) -> Result<Vec<GameStatus>> {
        let running = umm_launch::running_processes().unwrap_or_default();
        let (defs, _) = self.defs();
        defs.into_iter()
            .map(|def| self.status_with(def, &running))
            .collect()
    }

    /// One game's status, as [`Self::status`] gives it.
    pub fn game_status(&self, id: &str) -> Result<GameStatus> {
        let running = umm_launch::running_processes().unwrap_or_default();
        self.status_with(self.game_def(id)?, &running)
    }

    /// A game's status, with the names of the processes running (`running`).
    fn status_with(&self, def: GameDef, running: &[String]) -> Result<GameStatus> {
        let game = self.data.game(&def.id);
        let found = self.install_path(&def)?.filter(|(p, _)| p.is_dir());
        let profile_mod_counts = self.profile_mod_counts(&def)?;
        Ok(GameStatus {
            deployed: game.journal_path().exists(),
            running: def
                .process_names()
                .iter()
                .any(|n| running.iter().any(|p| p.eq_ignore_ascii_case(n))),
            mod_count: profile_mod_counts
                .get(&umm_store::main_profile(&game))
                .copied()
                .unwrap_or(0),
            profile_mod_counts,
            install: found.as_ref().map(|(p, _)| p.clone()),
            found_via: found.map(|(_, v)| v),
            def,
        })
    }

    /// How many mods each of the game's profiles has on, by profile: its enabled mods that are
    /// installed, its Workshop items it has on, and, for a game that loads every subscribed
    /// item, the user's subscriptions it does not name (on in every profile).
    fn profile_mod_counts(
        &self,
        def: &GameDef,
    ) -> Result<std::collections::BTreeMap<String, usize>> {
        let game = self.data.game(&def.id);
        let installed: std::collections::HashSet<String> = umm_store::list_mods(&game)?
            .into_iter()
            .map(|m| m.id)
            .collect();
        let subscribed = if workshop::workshop_control(def) == workshop::WorkshopControl::Steam {
            self.workshop_subscribed_ids(def).unwrap_or_default()
        } else {
            Default::default()
        };
        let mut out = std::collections::BTreeMap::new();
        for name in umm_store::list_profiles(&game) {
            let Ok(p) = umm_store::load_profile(&game, &name) else {
                continue;
            };
            let on = p
                .mods
                .iter()
                .filter(|e| e.enabled && (e.workshop_item().is_some() || installed.contains(&e.id)))
                .count();
            let unnamed = subscribed
                .iter()
                .filter(|i| !p.mods.iter().any(|e| e.workshop_item() == Some(i.as_str())))
                .count();
            out.insert(name, on + unnamed);
        }
        Ok(out)
    }

    pub fn set_install_path(&self, id: &str, path: &Path) -> Result<()> {
        let def = self.def(id)?;
        if !path.is_dir() {
            return Err(CoreError::Invalid(format!(
                "{} is not a folder",
                path.display()
            )));
        }
        if let Some(marker) = &def.def.detect.marker {
            let rel = umm_gamedef::RelPath::parse(marker)
                .map_err(|e| CoreError::Invalid(e.to_string()))?;
            if !rel.to_path(path).exists() {
                return Err(CoreError::Invalid(format!(
                    "{} does not contain \"{marker}\"; is this the right folder?",
                    path.display()
                )));
            }
        }
        self.edit_game_file(id, |text, origin| {
            umm_gamedef::edit::set_install_path(text, origin, Some(path))
        })?;
        Ok(())
    }

    /// Imports a mod and appends it, enabled, to `profile`.
    pub fn import(
        &self,
        id: &str,
        src: &Path,
        mut opts: ImportOptions,
        profile: &str,
    ) -> Result<ModMeta> {
        let def = self.def(id)?;
        let game = self.data.game(id);
        // Named and versioned by the site it came from, else (for some games) by its files.
        let (named, versioned) = (opts.name.is_some(), opts.version.is_some());
        // A mod (not the loader pack, whose paths UMM reads) gets a placement instead of
        // having its wrapper folders stripped: its files stay as extracted.
        let is_loader = def
            .def
            .loader
            .as_ref()
            .filter(|_| def.def.setup() == Some(LoaderSetup::Loader))
            .is_some_and(|l| opts.id.as_deref() == Some(l.own_pack()));
        let place = opts.unwrap && opts.layout == umm_store::Layout::Raw && !is_loader;
        let previous_meta = opts
            .id
            .as_deref()
            .and_then(|m| umm_store::load_mod(&game, m).ok());
        let previous = previous_meta.as_ref().and_then(|m| m.placement.clone());
        // Protected game files the mod was allowed to replace: still allowed for its update.
        let replaces = previous_meta
            .as_ref()
            .map(|m| m.replaces.clone())
            .unwrap_or_default();
        // The name the user gave the mod it replaces, and what they wrote about it: kept.
        let users_info = previous_meta
            .as_ref()
            .filter(|m| m.renamed || m.description.is_some())
            .map(|m| (m.renamed.then(|| m.name.clone()), m.description.clone()));
        opts.keep_top_dirs.extend(def.content_top_dirs());
        if let Ok(Some((root, _))) = self.install_path(&def.def) {
            if let Ok(rd) = fs::read_dir(&root) {
                opts.keep_top_dirs.extend(
                    rd.filter_map(|e| e.ok())
                        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                        .filter_map(|e| e.file_name().to_str().map(String::from)),
                );
            }
        }
        let meta = match self.thunderstore_layout(&def.def, src)? {
            // A Thunderstore package zip, for a game set up that way: lay it out like one.
            Some(LocalPackage {
                files,
                zip,
                manifest,
                package_files,
            }) => {
                if let Some(size) = umm_sources::thunderstore::layout::unpacked_size(&zip) {
                    umm_store::fsutil::check_space(game.root(), size, &manifest.name)
                        .map_err(|e| CoreError::Invalid(e.to_string()))?;
                }
                let staging = game.staging_dir().join(umm_store::fsutil::unique_suffix());
                let result = (|| -> Result<ModMeta> {
                    umm_sources::thunderstore::layout::write(&files, zip, &staging)?;
                    opts.package_files = package_files;
                    opts.move_source = true;
                    opts.name = opts.name.or(Some(manifest.name.replace('_', " ")));
                    if !manifest.version_number.is_empty() {
                        opts.version = opts.version.or(Some(manifest.version_number.clone()));
                    }
                    opts.layout = umm_store::Layout::Game;
                    opts.unwrap = false;
                    Ok(umm_store::import_mod(&game, &staging, &opts)?)
                })();
                let _ = fs::remove_dir_all(&staging);
                result?
            }
            None if place => {
                opts.unwrap = false;
                let meta = umm_store::import_mod(&game, src, &opts)?;
                let meta = self.place_imported(&def, meta, previous)?;
                self.fomod_imported(&def, meta, previous_meta.map(|m| (m.fomod, m.placement)))?
            }
            None => umm_store::import_mod(&game, src, &opts)?,
        };
        let meta = if replaces.is_empty() || !meta.replaces.is_empty() {
            meta
        } else {
            umm_store::set_replaces(&game, &meta.id, &replaces)?
        };
        let title = (!named)
            .then(|| crate::games::integration(&def.def))
            .flatten()
            .and_then(|g| g.mod_title(&game.mod_files_dir(&meta.id)));
        let meta = match title {
            Some((name, version)) => umm_store::set_title(
                &game,
                &meta.id,
                &name,
                version.as_deref().filter(|_| !versioned),
            )?,
            None => meta,
        };
        let meta = match users_info {
            Some((name, description)) if is_by_hand(&meta) => umm_store::set_info(
                &game,
                &meta.id,
                name.as_deref().unwrap_or(&meta.name),
                description.as_deref(),
            )?,
            _ => meta,
        };
        let mut p = umm_store::load_profile(&game, profile)?;
        if p.position(&meta.id).is_none() {
            p.mods.push(ProfileEntry::new(meta.id.clone(), true));
            umm_store::save_profile(&game, &p)?;
        }
        Ok(meta)
    }

    /// Names and describes a mod imported by hand, as the user says (`None` or blank clears the
    /// description). A mod from a site is refused: its name and description are the site's.
    pub fn set_mod_info(
        &self,
        id: &str,
        mod_id: &str,
        name: &str,
        description: Option<&str>,
    ) -> Result<ModMeta> {
        let game = self.data.game(id);
        let meta = umm_store::load_mod(&game, mod_id)?;
        if !is_by_hand(&meta) {
            return Err(CoreError::Invalid(format!(
                "{}'s name and description come from the site it was installed from",
                meta.name
            )));
        }
        if name.trim().is_empty() {
            return Err(CoreError::Invalid("a mod needs a name".into()));
        }
        Ok(umm_store::set_info(&game, mod_id, name, description)?)
    }

    /// For a game set up with its mod loader from Thunderstore, a `.zip` with a `manifest.json` is
    /// laid out the way Thunderstore packages are. `None` for anything else.
    fn thunderstore_layout(&self, def: &GameDef, src: &Path) -> Result<Option<LocalPackage>> {
        let ts = def.ts_loader().is_some();
        let zip = src
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        let (true, true, Some(community)) = (ts, zip, def.community()) else {
            return Ok(None);
        };
        use umm_sources::thunderstore::layout;
        let file = fs::File::open(src).ctx(|| format!("reading {}", src.display()))?;
        let mut zip = layout::open(std::io::BufReader::new(file))?;
        let Some(manifest) = layout::manifest_in(&mut zip)? else {
            return Ok(None);
        };
        let eco = self.ecosystem(false)?;
        let Some(m) = eco.community(community) else {
            return Ok(None);
        };
        let name = if manifest.name.is_empty() {
            "Local-Mod".to_string()
        } else {
            manifest.name.clone()
        };
        let files = layout::plan(&mut zip, &name, m.r2, None)?;
        let package_files = layout::package_files(&mut zip)?;
        Ok(Some(LocalPackage {
            files,
            zip,
            manifest,
            package_files,
        }))
    }

    pub fn mods(&self, id: &str) -> Result<Vec<ModMeta>> {
        Ok(umm_store::list_mods(&self.data.game(id))?)
    }

    /// Deletes a mod from the store and from every profile. Explicit user action only.
    pub fn remove_mod(&self, id: &str, mod_id: &str) -> Result<()> {
        let game = self.data.game(id);
        let _lock = GameLock::acquire(&game)?;
        if game.journal_path().exists() {
            return Err(CoreError::Deployed(id.into()));
        }
        umm_store::remove_mod(&game, mod_id)?;
        // What UMM made from it goes too: imported again, it starts over.
        patcher::forget_mod(&game, mod_id);
        weidu::forget_mod(&game, mod_id);
        for name in umm_store::list_profiles(&game) {
            let mut p = umm_store::load_profile(&game, &name)?;
            let before = p.mods.len();
            p.mods.retain(|m| m.id != mod_id);
            if p.mods.len() != before {
                umm_store::save_profile(&game, &p)?;
            }
        }
        // Its files also leave the profiles' runtime folders now, not at the next launch.
        self.resync_runtimes(id)?;
        Ok(())
    }

    /// Removes a mod from a profile. A stored mod no other profile has is deleted from UMM
    /// too, as by [`Self::remove_mod`] (`true` then). A Steam Workshop item only leaves the
    /// profile: its subscription stays.
    pub fn remove_from_profile(&self, id: &str, profile: &str, mod_id: &str) -> Result<bool> {
        let game = self.data.game(id);
        let stored = umm_store::load_mod(&game, mod_id).is_ok();
        // A profile that cannot be read counts as having it.
        let elsewhere = umm_store::list_profiles(&game)
            .iter()
            .filter(|p| p.as_str() != profile)
            .any(|p| {
                umm_store::load_profile(&game, p)
                    .map_or(true, |p| p.mods.iter().any(|m| m.id == mod_id))
            });
        if stored && !elsewhere {
            self.remove_mod(id, mod_id)?;
            return Ok(true);
        }
        let mut p = self.profile(id, profile)?;
        p.mods.retain(|m| m.id != mod_id);
        self.save_profile(id, &p)?;
        Ok(false)
    }

    /// The profiles each mod is in, by mod id.
    pub fn mod_profiles(
        &self,
        id: &str,
    ) -> Result<std::collections::BTreeMap<String, Vec<String>>> {
        let game = self.data.game(id);
        let mut out: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for name in umm_store::list_profiles(&game) {
            for m in umm_store::load_profile(&game, &name)?.mods {
                out.entry(m.id).or_default().push(name.clone());
            }
        }
        Ok(out)
    }

    pub fn profile(&self, id: &str, name: &str) -> Result<Profile> {
        Ok(umm_store::load_profile(&self.data.game(id), name)?)
    }

    /// Saves a profile, then removes the package versions no profile is pinned to any more.
    pub fn save_profile(&self, id: &str, profile: &Profile) -> Result<()> {
        let game = self.data.game(id);
        game.ensure()?;
        umm_store::save_profile(&game, profile)?;
        self.prune_versions(id)
    }

    /// Profile names: `Default` alone for a game without any saved.
    pub fn profiles(&self, id: &str) -> Vec<String> {
        umm_store::list_profiles(&self.data.game(id))
    }

    /// The profile shown first: Default when the game has it, else the first by name.
    pub fn main_profile(&self, id: &str) -> String {
        umm_store::main_profile(&self.data.game(id))
    }

    /// Creates a profile, optionally copying another profile's mod list and launch arguments.
    pub fn create_profile(&self, id: &str, name: &str, copy_from: Option<&str>) -> Result<Profile> {
        if self
            .profiles(id)
            .iter()
            .any(|p| p.eq_ignore_ascii_case(name))
        {
            return Err(CoreError::Invalid(format!(
                "a profile named \"{name}\" already exists"
            )));
        }
        let mut p = match copy_from {
            Some(src) => self.profile(id, src)?,
            None => Profile::new(name),
        };
        // The Default profile of a game without any saved stays, saved as it is.
        let game = self.data.game(id);
        if !umm_store::profile_saved(&game, DEFAULT_PROFILE)
            && self.profiles(id) == [DEFAULT_PROFILE]
        {
            self.save_profile(id, &Profile::new(DEFAULT_PROFILE))?;
        }
        p.name = name.to_string();
        self.save_profile(id, &p)?;
        Ok(p)
    }

    /// Renames a profile, with what UMM keeps for it: its runtime folder (configs the game
    /// wrote), its copies of mods' settings files and its WeiDU install. Refused while the game
    /// runs or is deployed with it, and for a name another profile has.
    pub fn rename_profile(&self, id: &str, from: &str, to: &str) -> Result<Profile> {
        let to = to.trim();
        if to.is_empty() {
            return Err(CoreError::Invalid("a profile needs a name".into()));
        }
        if to == from {
            return self.profile(id, from);
        }
        // Another profile's name; only the case of its own may change.
        if self
            .profiles(id)
            .iter()
            .any(|p| p.eq_ignore_ascii_case(to) && !p.eq_ignore_ascii_case(from))
        {
            return Err(CoreError::Invalid(format!(
                "a profile named \"{to}\" already exists"
            )));
        }
        let def = self.def(id)?;
        self.ensure_not_running(&def.def)?;
        let game = self.data.game(id);
        let _lock = GameLock::acquire(&game)?;
        if let Ok(Some(j)) = Journal::load(&game.journal_path()) {
            if j.profile == from {
                return Err(CoreError::Deployed(id.into()));
            }
        }
        let mut p = umm_store::load_profile(&game, from)?;
        let saved = umm_store::profile_saved(&game, from);
        let old = game.profiles_dir().join(format!("{from}.toml"));
        // A change of case only: the file itself takes the new name first (one file to
        // Windows, two to Linux), then is saved with it.
        let case_only = from.eq_ignore_ascii_case(to);
        if saved && case_only {
            move_dir(&old, &game.profiles_dir().join(format!("{to}.toml")))?;
        }
        p.name = to.to_string();
        // Checks the new name makes a file name.
        game.ensure()?;
        umm_store::save_profile(&game, &p).map_err(|e| match e {
            umm_store::StoreError::InvalidId(_) => CoreError::Invalid(format!(
                "\"{to}\" cannot be a profile's name (it must be a file name)"
            )),
            e => e.into(),
        })?;
        if saved && !case_only {
            fs::remove_file(&old).ctx(|| format!("removing {}", old.display()))?;
        }
        for (a, b) in [
            (game.runtime_dir(from), game.runtime_dir(to)),
            (game.settings_dir(from), game.settings_dir(to)),
            (game.kept_dir(from), game.kept_dir(to)),
        ] {
            move_dir(&a, &b)?;
        }
        weidu::rename_profile(&game, from, to).ctx(|| format!("moving {from}'s WeiDU install"))?;
        Ok(p)
    }

    /// Deletes a profile, as [`Self::delete_profile_only`], and the mods no other profile has
    /// (see [`Self::mods_only_in`]). Explicit user action only. Returns the ids of the mods
    /// deleted.
    pub fn delete_profile(&self, id: &str, name: &str) -> Result<Vec<String>> {
        let only_here = self.mods_only_in(id, name)?;
        // Deleting mods needs the game folder restored: refused before anything goes.
        if !only_here.is_empty() && self.data.game(id).journal_path().exists() {
            return Err(CoreError::Deployed(id.into()));
        }
        self.delete_profile_only(id, name)?;
        for m in &only_here {
            self.remove_mod(id, m)?;
        }
        Ok(only_here)
    }

    /// The installed mods `profile` has that no other profile has: what deleting it deletes.
    /// Steam Workshop items are not installed mods: their subscriptions stay.
    pub fn mods_only_in(&self, id: &str, profile: &str) -> Result<Vec<String>> {
        let stored: std::collections::HashSet<String> =
            self.mods(id)?.into_iter().map(|m| m.id).collect();
        Ok(self
            .mod_profiles(id)?
            .into_iter()
            .filter(|(m, ps)| stored.contains(m) && ps.len() == 1 && ps[0] == profile)
            .map(|(m, _)| m)
            .collect())
    }

    /// Deletes a profile, its runtime folder (configs the game wrote for that profile), its
    /// copies of mods' settings files, the files the game made while it was deployed and its
    /// WeiDU install. Mods in the store are kept. A
    /// game's last profile is not deleted.
    pub(crate) fn delete_profile_only(&self, id: &str, name: &str) -> Result<()> {
        if self.profiles(id).len() <= 1 {
            return Err(CoreError::Invalid(
                "a game's only profile cannot be deleted: create another first".into(),
            ));
        }
        let game = self.data.game(id);
        let _lock = GameLock::acquire(&game)?;
        if let Ok(Some(j)) = Journal::load(&game.journal_path()) {
            if j.profile == name {
                return Err(CoreError::Deployed(id.into()));
            }
        }
        // Validates the name and confirms the profile exists.
        self.profile(id, name)?;
        let file = game.profiles_dir().join(format!("{name}.toml"));
        fs::remove_file(&file).ctx(|| format!("removing {}", file.display()))?;
        for dir in [
            game.runtime_dir(name),
            game.settings_dir(name),
            game.kept_dir(name),
        ] {
            if dir.exists() {
                fs::remove_dir_all(&dir).ctx(|| format!("removing {}", dir.display()))?;
            }
        }
        weidu::forget_profile(&game, name).ctx(|| format!("removing {name}'s WeiDU install"))?;
        drop(_lock);
        // Package versions only this profile was pinned to.
        self.prune_versions(id)
    }

    pub fn plan(&self, id: &str, profile: &str) -> Result<Plan> {
        let def = self.def(id)?;
        let game = self.data.game(id);
        let profile = self.deployed_profile(&def.def, profile)?;
        let root = self.install_path(&def.def)?.map(|(p, _)| p);
        let mut plan = build_plan(&game, &def, &profile, root.as_deref())?;
        plan.folders = self.resolve_folders(&def)?;
        if let Some(r) = &root {
            self.add_patches(&def, &profile, r, &mut plan, false, &mut |_| {})?;
            self.add_weidu(&def, &profile, r, &mut plan, false)?;
        }
        self.plan_zips(&def, &profile, &mut plan)?;
        Ok(plan)
    }

    /// Places the profile's mods in the game folder. Pair with [`Session::revert`].
    pub fn deploy(&self, id: &str, profile: &str, faults: &mut Faults) -> Result<Journal> {
        Ok(self.deploy_profile(id, profile, faults, &mut |_| {})?.0)
    }

    /// True if one of the game's processes is running.
    pub fn is_running(&self, def: &GameDef) -> Result<bool> {
        umm_launch::is_any_running(&def.process_names())
            .map_err(|e| CoreError::Invalid(format!("listing processes: {e}")))
    }

    fn ensure_not_running(&self, def: &GameDef) -> Result<()> {
        if self.is_running(def)? {
            return Err(CoreError::GameRunning(def.id.clone()));
        }
        Ok(())
    }

    /// Undoes a deployment (or an interrupted one). `Ok(None)` if nothing was deployed.
    ///
    /// If the game folder no longer exists (uninstalled, or on a drive that is not connected),
    /// nothing is touched unless `discard_if_game_missing` is set; then the journal and backups
    /// are dropped. The mod store and profiles are never touched by recovery.
    pub fn revert(
        &self,
        id: &str,
        discard_if_game_missing: bool,
        faults: &mut Faults,
    ) -> Result<Option<RevertReport>> {
        let game = self.data.game(id);
        if !game.journal_path().exists() {
            return Ok(None);
        }
        if let Ok(def) = self.def(id) {
            self.ensure_not_running(&def.def)?;
        }
        let _lock = GameLock::acquire(&game)?;
        let Some(mut journal) = Journal::load(&game.journal_path())? else {
            return Ok(None);
        };
        if !journal.game_root.is_dir() {
            if !discard_if_game_missing {
                return Err(DeployError::GameRootMissing(journal.game_root).into());
            }
            let _ = fs::remove_file(game.generated_dir().join("godotml-hooks.owned"));
            if !journal.backup_in_game && journal.backup_root.exists() {
                fs::remove_dir_all(&journal.backup_root)
                    .ctx(|| format!("removing {}", journal.backup_root.display()))?;
            }
            fs::remove_file(game.journal_path())
                .ctx(|| format!("removing {}", game.journal_path().display()))?;
            return Ok(Some(RevertReport::default()));
        }
        // The Godot Mod Loader's hook pack goes back to the profile. A failure leaves it, and
        // the mark, for the next revert: the mods still go.
        let _ = self.take_godotml_hooks(&game, &journal.game_root);
        Ok(Some(revert(&game, &mut journal, faults)?))
    }

    /// Reverts every game with a leftover journal. Run at startup.
    pub fn recover_all(
        &self,
        discard_if_game_missing: bool,
    ) -> Vec<(String, Result<Option<RevertReport>>)> {
        self.recover_all_but(discard_if_game_missing, None)
    }

    /// [`Self::recover_all`], but for `playing`, a game whose session is going on.
    pub fn recover_all_but(
        &self,
        discard_if_game_missing: bool,
        playing: Option<&str>,
    ) -> Vec<(String, Result<Option<RevertReport>>)> {
        self.data
            .games_with_data()
            .into_iter()
            .filter(|id| Some(id.as_str()) != playing)
            .filter(|id| self.data.game(id).journal_path().exists())
            .map(|id| {
                let r = self.revert(&id, discard_if_game_missing, &mut Faults::none());
                (id, r)
            })
            .collect()
    }

    /// Removes a game from UMM: its folder under `games/`, with its definition, mods,
    /// profiles and settings. Explicit user action only; refused while mods are deployed.
    /// The game's own install folder is never touched.
    pub fn delete_game_data(&self, id: &str) -> Result<()> {
        if !umm_gamedef::is_valid_id(id) {
            return Err(CoreError::UnknownGame(id.into()));
        }
        let game = self.data.game(id);
        if game.exists() {
            {
                let _lock = GameLock::acquire(&game)?;
                if game.journal_path().exists() {
                    return Err(CoreError::Deployed(id.into()));
                }
            }
            fs::remove_dir_all(game.root())
                .ctx(|| format!("removing {}", game.root().display()))?;
        }
        Ok(())
    }

    /// Checks a game's state in UMM and on disk. Installed mods' files are checked by size, or
    /// read in full with [`Verify::Contents`].
    pub fn doctor(&self, id: &str, files: Verify) -> Result<Vec<Finding>> {
        doctor::run(self, id, files)
    }
}

/// A mod imported by hand, not installed from a site (whose name and description it keeps).
fn is_by_hand(m: &ModMeta) -> bool {
    m.thunderstore.is_none() && m.nexus.is_none() && m.gamebanana.is_none() && m.modio.is_none()
}

/// Why a game cannot be handled on a system other than Windows, where UMM supports only
/// Windows games that Steam runs through Proton for now.
pub(crate) fn not_through_proton(name: &str) -> CoreError {
    CoreError::Invalid(format!(
        "{name} is not run through Proton: on this system UMM supports only Windows games \
         that Steam runs through Proton for now. To use it, pick a Proton version in the \
         game's Compatibility settings on Steam, start it once, then try again."
    ))
}

/// Moves a profile's file or folder to its new name, when it has one. A change of case alone
/// goes through another name, as Windows takes the two for the same file (and Linux, for two).
pub(crate) fn move_dir(from: &Path, to: &Path) -> Result<()> {
    if !from.exists() || from == to {
        return Ok(());
    }
    let same = from
        .to_string_lossy()
        .eq_ignore_ascii_case(&to.to_string_lossy());
    if to.exists() && !same {
        return Err(CoreError::Invalid(format!(
            "{} is in the way; move it aside first",
            to.display()
        )));
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).ctx(|| format!("creating {}", parent.display()))?;
    }
    if same {
        let mut step = from.as_os_str().to_owned();
        step.push(".renaming");
        let step = PathBuf::from(step);
        umm_store::fsutil::rename_dir(from, &step).ctx(|| format!("moving {}", from.display()))?;
        umm_store::fsutil::rename_dir(&step, to).ctx(|| format!("moving {}", step.display()))?;
    } else {
        umm_store::fsutil::rename_dir(from, to).ctx(|| format!("moving {}", from.display()))?;
    }
    Ok(())
}

/// Whether a file is a Windows program (it starts as one: `MZ`), whatever its name.
pub(crate) fn is_windows_program(path: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 2];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok_and(|()| &magic == b"MZ")
}

/// Refuses a Windows program (a patcher or an installer a mod ships) on other systems,
/// where UMM does not yet run them through Wine or Proton: a clear reason rather than the
/// system's "exec format error".
pub(crate) fn windows_program(exe: &Path) -> std::io::Result<()> {
    if cfg!(windows) || !is_windows_program(exe) {
        return Ok(());
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "it is a Windows program, which UMM cannot run on this system yet",
    ))
}
