use crate::DeployError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use umm_gamedef::RelPath;
use umm_store::fsutil::{write_atomic, IoCtx};

pub const JOURNAL_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Applying,
    Deployed,
    Reverting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Hardlink,
    Copy,
}

/// One change to the game folder, with enough information to undo it from any state.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Op {
    /// A folder that did not exist before.
    Mkdir { path: RelPath },
    /// A file that did not exist before.
    Add {
        path: RelPath,
        method: Method,
        src: PathBuf,
        hash: String,
        size: u64,
        /// A profile's copy of a mod's settings file: the game's edits to it are saved back
        /// into `src` when mods are restored, rather than set aside.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        keep_edits: bool,
    },
    /// A game file moved to `backup_root/<path>` and replaced by a mod file.
    Replace {
        path: RelPath,
        method: Method,
        src: PathBuf,
        hash: String,
        size: u64,
        orig_hash: String,
        /// A profile's copy of a mod's settings file: the game's edits to it are saved back
        /// into `src` when mods are restored, rather than set aside.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        keep_edits: bool,
    },
    /// A file outside the game folder that UMM writes while mods are deployed (a game's
    /// plugin list): its original copied to `backup` first, if there was one.
    External {
        path: PathBuf,
        /// UMM's version, in the data folder.
        src: PathBuf,
        hash: String,
        /// `None`: the file did not exist.
        orig_hash: Option<String>,
        backup: PathBuf,
        /// See [`crate::PlannedExternal::tolerated`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tolerated: Vec<String>,
    },
    /// One key of an ini file (or JSON file) outside the game folder, set while mods are
    /// deployed. Only the key is undone, so other changes to the file (the game's own
    /// settings) are kept.
    IniSet {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "umm_gamedef::SettingFormat::is_ini")]
        format: umm_gamedef::SettingFormat,
        section: String,
        key: String,
        value: String,
        /// `None`: the file did not set the key.
        orig: Option<String>,
        /// UMM created the file; it is deleted again if nothing else was added to it.
        #[serde(default)]
        created: bool,
        /// The file had no such section; it is removed again once empty.
        #[serde(default)]
        section_added: bool,
    },
    /// Entries added to a list block of a file outside the game folder while mods are
    /// deployed (Crusader Kings II's `last_mods` in `settings.txt`), or put in place of the
    /// list's own. Only these entries are taken out again (the list's own put back), so the
    /// game's own changes to the file are kept.
    ListAdd {
        path: PathBuf,
        key: String,
        #[serde(default, skip_serializing_if = "crate::ListFormat::is_default")]
        format: crate::ListFormat,
        /// The entries the list did not have.
        added: Vec<String>,
        /// UMM created the file; it is deleted again if nothing else was added to it.
        #[serde(default)]
        created: bool,
        /// The file had no such list; it is removed again once empty.
        #[serde(default)]
        block_added: bool,
        /// The list's own entries that entries of `added` replaced (see
        /// [`crate::PlannedList::replace`]), as they were: put back in their place afterwards.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        replaced: Vec<String>,
    },
}

impl Op {
    /// The path it changes, for messages.
    pub fn label(&self) -> String {
        match self {
            Op::Mkdir { path } | Op::Add { path, .. } | Op::Replace { path, .. } => {
                path.to_string()
            }
            Op::External { path, .. } => path.display().to_string(),
            Op::ListAdd { path, key, .. } => format!("{} {key}", path.display()),
            Op::IniSet {
                path, section, key, ..
            } => crate::apply::op_label(path, section, key),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Journal {
    pub version: u32,
    pub game: String,
    pub profile: String,
    pub game_root: PathBuf,
    pub backup_root: PathBuf,
    /// True when backups live inside the game folder (data folder on another drive).
    pub backup_in_game: bool,
    pub started_unix: u64,
    pub phase: Phase,
    pub ops: Vec<Op>,
    /// Folders outside the game folder that `@<name>/...` paths are in, as they were when
    /// deployed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub folders: BTreeMap<String, PathBuf>,
    /// Folders the game makes because of files deployed (see [`crate::Plan::derived`]),
    /// which did not exist when deployed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub derived: Vec<Derived>,
    /// Being reverted after it was fully deployed (not rolled back from a failed or
    /// interrupted deploy): a file put back from the profile's store that is gone was
    /// deleted by the game, so its copy in the store goes too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub was_deployed: bool,
}

/// A folder the game makes because of a file deployed, which did not exist when deployed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Derived {
    pub path: RelPath,
    /// The outermost of its folders that did not exist either (itself, or one it is in):
    /// those up to it are removed again once empty.
    pub from: RelPath,
}

/// Where a path goes: in one of the named `folders` when it starts with `@<name>/` and one is
/// so named, else in the game folder.
pub fn resolve(game_root: &Path, folders: &BTreeMap<String, PathBuf>, rel: &RelPath) -> PathBuf {
    if let Some(name) = rel.first().and_then(|f| f.strip_prefix('@')) {
        if let Some(dir) = folders.get(name) {
            return rel.strip_components(1).to_path(dir);
        }
    }
    rel.to_path(game_root)
}

/// Whether a path is a named folder's root itself (`@<name>`).
pub fn is_folder_root(folders: &BTreeMap<String, PathBuf>, rel: &RelPath) -> bool {
    rel.depth() == 1
        && rel
            .first()
            .and_then(|f| f.strip_prefix('@'))
            .is_some_and(|n| folders.contains_key(n))
}

impl Journal {
    pub fn load(path: &Path) -> Result<Option<Journal>, DeployError> {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(
                    umm_store::fsutil::io_err(e, format!("reading {}", path.display())).into(),
                )
            }
        };
        let j: Journal = serde_json::from_slice(&bytes).map_err(|e| DeployError::Journal {
            path: path.to_path_buf(),
            message: e.to_string(),
        })?;
        // A journal left by an older UMM (a crash, then an update) must still be undone: each
        // later version converts older ones here. A newer one is refused, untouched.
        if j.version > JOURNAL_VERSION {
            return Err(DeployError::Journal {
                path: path.to_path_buf(),
                message: format!(
                    "written by a newer version of UMM (journal version {}); undo it with that version",
                    j.version
                ),
            });
        }
        if j.version < 1 {
            return Err(DeployError::Journal {
                path: path.to_path_buf(),
                message: format!("unknown journal version {}", j.version),
            });
        }
        Ok(Some(j))
    }

    pub fn save(&self, path: &Path) -> Result<(), DeployError> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| DeployError::Journal {
            path: path.to_path_buf(),
            message: e.to_string(),
        })?;
        write_atomic(path, &bytes).ctx(|| format!("writing {}", path.display()))?;
        Ok(())
    }

    pub fn target(&self, rel: &RelPath) -> PathBuf {
        resolve(&self.game_root, &self.folders, rel)
    }

    pub fn backup(&self, rel: &RelPath) -> PathBuf {
        rel.to_path(&self.backup_root)
    }
}
