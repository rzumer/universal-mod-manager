//! The data directory: game definitions, per-game mod store, profiles, backups and journal.
//!
//! Nothing here ever lives inside a game folder, so uninstalling or reinstalling a game leaves
//! mods, profiles and settings untouched. Game data is deleted only on an explicit request.

// UnRAR (in `unrar`'s `unrar_sys`) calls advapi32's OpenProcessToken and CryptGenRandom but
// does not ask for the library: linked here, or a binary nothing else links it into fails.
#[cfg(windows)]
#[link(name = "advapi32")]
extern "system" {}

pub mod fsutil;
pub mod migrate;
mod mods;
mod placement;
mod profile;
mod relocate;
pub mod versions;

pub use relocate::{moved_to, relocate, LOCATION_FILE};

pub use fsutil::{IoCtx, IoError};
pub use migrate::Upgrade;
pub use mods::{
    archive_kind, extract_zip, import_mod, list_mods, load_mod, name_archive, remove_mod,
    set_fomod, set_info, set_placement, set_replaces, set_requires, set_title, slugify,
    sniff_archive, verify_mod, ArchiveKind, FileIssue, FileRecord, FomodChoice, FomodFile,
    FomodMeta, GameBananaMeta, ImportOptions, Layout, ModIoMeta, ModMeta, NexusMeta, Requirement,
    ThunderstoreMeta, Verify, MOD_META_FILE,
};
pub use placement::{LeftOut, Placement, Placer};
pub use profile::{
    list_profiles, load_profile, main_profile, profile_saved, save_profile, CollectionRecord,
    Profile, ProfileEntry, DEFAULT_PROFILE, WORKSHOP_PREFIX,
};

use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use umm_gamedef::RelPathError;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Io(#[from] IoError),
    #[error("{path}: {source}")]
    TomlDe {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    #[error("serializing TOML: {0}")]
    TomlSer(#[from] toml::ser::Error),
    #[error("mod \"{0}\" already exists")]
    ModExists(String),
    #[error("mod \"{0}\" not found")]
    ModNotFound(String),
    #[error("profile \"{0}\" not found")]
    ProfileNotFound(String),
    #[error("invalid id or name \"{0}\"")]
    InvalidId(String),
    #[error("the mod contains no files")]
    EmptyMod,
    #[error("unsupported mod source {0} (expected a folder, or a .zip, .7z or .rar file)")]
    Unsupported(PathBuf),
    #[error("{}: {message}", path.display())]
    Archive { path: PathBuf, message: String },
    #[error("{0} is a symlink; symlinks are not imported")]
    Symlink(PathBuf),
    #[error("zip: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("archive entry \"{0}\" would be extracted outside the mod folder")]
    UnsafeEntry(String),
    #[error(transparent)]
    Path(#[from] RelPathError),
    #[error("placement: {0}")]
    Placement(String),
    #[error(
        "this data folder was written by a newer version of UMM (format {found}; this one reads up to {DATA_FORMAT}); update UMM to use it"
    )]
    NewerFormat { found: u32 },
    #[error("this data folder has an unknown format, {0}")]
    UnknownFormat(u32),
    #[error("upgrading the data folder from format {from}: {message}")]
    Migration { from: u32, message: String },
    #[error("moving the data folder: {0}")]
    Relocate(String),
    #[error(
        "the data folder was moved to {}, which is not there (is its drive connected?)",
        .0.display()
    )]
    MovedFolderMissing(PathBuf),
}

/// The data folder's format: how everything in it is written (game files, mods, profiles,
/// journals). It changes only for what an older UMM would misread, and a newer UMM upgrades
/// an older folder ([`upgrade`]); an older UMM refuses a newer one rather than lose what it
/// cannot read. New optional fields need no new format.
pub const DATA_FORMAT: u32 = 1;

/// The file at the top of the data folder naming its format.
pub const FORMAT_FILE: &str = "umm.toml";

#[derive(serde::Serialize, serde::Deserialize)]
struct FormatFile {
    format: u32,
}

/// Upgrades a data folder written in an older format, one format at a time (see
/// [`migrate`]).
fn upgrade(root: &Path, from: u32) -> Result<Upgrade> {
    migrate::migrate(root, from, DATA_FORMAT, migrate::MIGRATIONS)
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

pub(crate) fn read_toml<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).ctx(|| format!("reading {}", path.display()))?;
    toml::from_str(&text).map_err(|source| StoreError::TomlDe {
        path: path.to_path_buf(),
        source: Box::new(source),
    })
}

pub(crate) fn write_toml<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    mods::forget_read(path);
    let text = toml::to_string_pretty(value)?;
    fsutil::write_atomic(path, text.as_bytes()).ctx(|| format!("writing {}", path.display()))?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct DataDir {
    root: PathBuf,
    /// The upgrade from an older format done when it was opened, if any.
    upgraded: Option<Upgrade>,
}

impl DataDir {
    /// The data folder's usual place: `umm` in the platform's data folder, `%APPDATA%\umm` on
    /// Windows, `~/.local/share/umm` (`$XDG_DATA_HOME`) on Linux.
    pub fn usual_root() -> PathBuf {
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("umm")
    }

    /// The data folder: `UMM_DATA` if set, else where it was moved to (recorded in its usual
    /// place), else its usual place.
    pub fn locate() -> Result<PathBuf> {
        if let Some(p) = std::env::var_os("UMM_DATA") {
            return Ok(PathBuf::from(p));
        }
        let usual = Self::usual_root();
        match moved_to(&usual)? {
            // Not quietly a new, empty one in its place: the data is on a drive not there.
            Some(p) if !p.is_dir() => Err(StoreError::MovedFolderMissing(p)),
            Some(p) => Ok(p),
            None => Ok(usual),
        }
    }

    /// [`DataDir::locate`], or the usual place when that fails: for saying where it is.
    pub fn default_root() -> PathBuf {
        Self::locate().unwrap_or_else(|_| Self::usual_root())
    }

    /// Opens the data folder, creating it if needed. One written by a newer UMM is refused;
    /// one in an older format is upgraded first.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        let games = root.join("games");
        fs::create_dir_all(&games).ctx(|| format!("creating {}", games.display()))?;
        let marker = root.join(FORMAT_FILE);
        let mut upgraded = None;
        if marker.is_file() {
            let found = read_toml::<FormatFile>(&marker)?.format;
            match found.cmp(&DATA_FORMAT) {
                std::cmp::Ordering::Greater => return Err(StoreError::NewerFormat { found }),
                std::cmp::Ordering::Less => upgraded = Some(upgrade(&root, found)?),
                std::cmp::Ordering::Equal => {
                    return Ok(Self {
                        root,
                        upgraded: None,
                    })
                }
            }
        }
        // A new folder, or one from before the marker (written as format 1), or just upgraded.
        write_toml(
            &marker,
            &FormatFile {
                format: DATA_FORMAT,
            },
        )?;
        Ok(Self { root, upgraded })
    }

    /// The upgrade from an older format done when the folder was opened, if any.
    pub fn upgraded(&self) -> Option<&Upgrade> {
        self.upgraded.as_ref()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn games_dir(&self) -> PathBuf {
        self.root.join("games")
    }

    pub fn game(&self, id: &str) -> GameDir {
        GameDir {
            id: id.to_string(),
            root: self.games_dir().join(id),
        }
    }

    /// Ids of every game that has data on disk, installed or not.
    pub fn games_with_data(&self) -> Vec<String> {
        let Ok(rd) = fs::read_dir(self.games_dir()) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = rd
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().to_str().map(String::from))
            .collect();
        ids.sort();
        ids
    }
}

/// Per-game folder inside the data directory.
#[derive(Debug, Clone)]
pub struct GameDir {
    pub id: String,
    root: PathBuf,
}

impl GameDir {
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn exists(&self) -> bool {
        self.root.is_dir()
    }
    pub fn ensure(&self) -> Result<()> {
        for p in [self.mods_dir(), self.profiles_dir()] {
            fs::create_dir_all(&p).ctx(|| format!("creating {}", p.display()))?;
        }
        Ok(())
    }
    pub fn mods_dir(&self) -> PathBuf {
        self.root.join("mods")
    }
    pub fn mod_dir(&self, id: &str) -> PathBuf {
        self.mods_dir().join(id)
    }
    /// The mod's content, laid out as it was in the archive.
    pub fn mod_files_dir(&self, id: &str) -> PathBuf {
        self.mod_dir(id).join("files")
    }
    /// A Thunderstore package's own files (manifest, icon, readme), kept for the interface
    /// and never deployed.
    pub fn mod_package_dir(&self, id: &str) -> PathBuf {
        self.mod_dir(id).join("package")
    }
    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }
    pub fn backups_dir(&self) -> PathBuf {
        self.root.join("backups")
    }
    pub fn quarantine_dir(&self) -> PathBuf {
        self.root.join("quarantine")
    }
    pub fn staging_dir(&self) -> PathBuf {
        self.root.join(".staging")
    }
    pub fn journal_path(&self) -> PathBuf {
        self.root.join("journal.json")
    }
    /// The last deployment undone: its journal, and what undoing it did (see `umm_deploy::Undone`).
    pub fn last_deployment_path(&self) -> PathBuf {
        self.root.join("last-deployment.json")
    }
    pub fn lock_path(&self) -> PathBuf {
        self.root.join("state.lock")
    }
    /// The game's definition, which also holds what UMM sets for it (install path, mod
    /// loader).
    pub fn def_path(&self) -> PathBuf {
        self.root.join(umm_gamedef::GAME_FILE)
    }
    /// Per-profile folder a Doorstop-style loader is pointed at. Kept between launches, so
    /// configs and logs the game writes there survive.
    pub fn runtime_dir(&self, profile: &str) -> PathBuf {
        self.root.join("runtime").join(profile)
    }
    /// A profile's copies of mods' settings files that go in the game folder (or a folder of
    /// the game's outside it), by their path there: placed instead of the mods' own, and
    /// updated with the game's edits when mods are restored.
    pub fn settings_dir(&self, profile: &str) -> PathBuf {
        self.root.join("settings").join(profile)
    }
    /// Files the game made in the game folder while a profile's mods were deployed (in
    /// folders UMM created, or that the game makes because of a mod's file), by their path
    /// there: moved here when mods are restored, and put back when the profile is deployed
    /// again and their folder is wanted.
    pub fn kept_dir(&self, profile: &str) -> PathBuf {
        self.root.join("kept").join(profile)
    }
    /// Files UMM generates itself (e.g. `steam_appid.txt`).
    pub fn generated_dir(&self) -> PathBuf {
        self.root.join("generated")
    }
}
