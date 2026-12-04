//! Profiles: named, ordered lists of mods. Later entries win file conflicts.

use crate::{read_toml, write_toml, GameDir, Result, StoreError};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use umm_gamedef::RelPath;

pub const DEFAULT_PROFILE: &str = "Default";

/// How a profile names a Steam Workshop item: `workshop:<item id>`. These entries are not
/// mods in the store (Steam keeps their files), so deploys never place them; for a game whose
/// mod list UMM writes, an entry turns the item on or off there.
pub const WORKSHOP_PREFIX: &str = "workshop:";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub mods: Vec<ProfileEntry>,
    /// Extra arguments passed to the game on launch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub launch_args: Vec<String>,
    /// The Steam Workshop collections its items were added from, as they were then: to show
    /// what a collection added or dropped since.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<CollectionRecord>,
}

/// A Steam Workshop collection a profile's items were added from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionRecord {
    /// Its id on the Workshop.
    pub id: String,
    #[serde(default)]
    pub title: String,
    /// The items it held when last added, in its order.
    #[serde(default)]
    pub items: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub id: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// The version this profile is pinned to (Thunderstore packages); `None` follows the
    /// latest installed version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// For a Workshop item on another Steam app's Workshop than the game's own (Terraria's,
    /// for tModLoader, which loads its resource packs): that app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<u32>,
}

impl ProfileEntry {
    /// The Workshop item this entry names, if it is one.
    pub fn workshop_item(&self) -> Option<&str> {
        self.id
            .strip_prefix(WORKSHOP_PREFIX)
            .filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit()))
    }

    /// An entry following the latest installed version.
    pub fn new(id: impl Into<String>, enabled: bool) -> Self {
        Self {
            id: id.into(),
            enabled,
            version: None,
            app: None,
        }
    }
}

fn yes() -> bool {
    true
}

impl Profile {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            mods: Vec::new(),
            launch_args: Vec::new(),
            collections: Vec::new(),
        }
    }

    /// The enabled mods in the store, in order (not Workshop items).
    pub fn enabled_ids(&self) -> impl Iterator<Item = &str> {
        self.enabled().map(|m| m.id.as_str())
    }

    /// The enabled entries for mods in the store, in order (not Workshop items).
    pub fn enabled(&self) -> impl Iterator<Item = &ProfileEntry> {
        self.mods
            .iter()
            .filter(|m| m.enabled && m.workshop_item().is_none())
    }

    /// The Workshop items the profile has, each with whether it is enabled, in order.
    pub fn workshop(&self) -> impl Iterator<Item = (&str, bool)> {
        self.mods
            .iter()
            .filter_map(|m| Some((m.workshop_item()?, m.enabled)))
    }

    /// The version the profile is pinned to for this mod, if any.
    pub fn pin(&self, id: &str) -> Option<&str> {
        self.mods
            .iter()
            .find(|m| m.id == id)
            .and_then(|m| m.version.as_deref())
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        self.mods.iter().position(|m| m.id == id)
    }
}

fn profile_path(game: &GameDir, name: &str) -> Result<PathBuf> {
    // The name becomes a file name, so it must be one safe path component.
    let rel = RelPath::parse(name).map_err(|_| StoreError::InvalidId(name.to_string()))?;
    if rel.depth() != 1 {
        return Err(StoreError::InvalidId(name.to_string()));
    }
    Ok(game.profiles_dir().join(format!("{name}.toml")))
}

/// Loads a profile. A game without any profile saved has the Default profile, empty, until
/// one is.
pub fn load_profile(game: &GameDir, name: &str) -> Result<Profile> {
    let p = profile_path(game, name)?;
    if !p.exists() {
        if name == DEFAULT_PROFILE && saved_profiles(game).is_empty() {
            return Ok(Profile::new(name));
        }
        return Err(StoreError::ProfileNotFound(name.to_string()));
    }
    read_toml(&p)
}

/// Whether a profile of this name is saved (the Default profile of a game without any is
/// not, until it is first saved).
pub fn profile_saved(game: &GameDir, name: &str) -> bool {
    profile_path(game, name).is_ok_and(|p| p.is_file())
}

pub fn save_profile(game: &GameDir, profile: &Profile) -> Result<()> {
    write_toml(&profile_path(game, &profile.name)?, profile)
}

/// The game's profiles, by name: the Default profile alone for a game without any saved.
pub fn list_profiles(game: &GameDir) -> Vec<String> {
    let mut names = saved_profiles(game);
    if names.is_empty() {
        names.push(DEFAULT_PROFILE.to_string());
    }
    names
}

/// The profile shown first: Default when the game has it, else the first by name.
pub fn main_profile(game: &GameDir) -> String {
    let names = list_profiles(game);
    if names.iter().any(|n| n == DEFAULT_PROFILE) {
        DEFAULT_PROFILE.to_string()
    } else {
        names
            .into_iter()
            .next()
            .unwrap_or_else(|| DEFAULT_PROFILE.into())
    }
}

/// The profiles saved, by name.
fn saved_profiles(game: &GameDir) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(game.profiles_dir())
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension()? == "toml").then(|| p.file_stem()?.to_str().map(String::from))?
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}
