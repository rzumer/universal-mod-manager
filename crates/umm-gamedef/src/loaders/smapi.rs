//! SMAPI, Stardew Valley's mod loader: its own exe, which starts the game with it loaded,
//! given its mod folder as a launch argument. It comes from Nexus Mods (or its own site) as an
//! installer, imported as a mod: UMM puts its files in the game folder at deploy, as the
//! installer would.

use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule, Loader};

/// Loader kind for SMAPI.
pub const SMAPI_KIND: &str = "smapi";
/// SMAPI's mod folder, in the runtime folder, and the flag pointing it there.
pub const SMAPI_MODS_DIR: &str = "Mods";
pub const SMAPI_MODS_FLAG: &str = "--mods-path";
/// Its exe in the game folder, which starts the game: Windows', and the Linux and macOS one.
pub const SMAPI_EXE: &str = "StardewModdingAPI.exe";
pub const SMAPI_UNIX_EXE: &str = "StardewModdingAPI";
/// The file its exe needs beside it.
pub const SMAPI_DLL: &str = "StardewModdingAPI.dll";
/// Its installer's bundle (a zip of what goes in the game folder) for each system, in the
/// installer's folder.
pub const SMAPI_BUNDLES: &[(&str, &str)] = &[
    ("windows", "internal/windows/install.dat"),
    ("linux", "internal/linux/install.dat"),
    ("macos", "internal/macOS/install.dat"),
];
/// The game's `.deps.json`, which SMAPI's installer copies as its own.
pub const STARDEW_DEPS: &str = "Stardew Valley.deps.json";
pub const SMAPI_DEPS: &str = "StardewModdingAPI.deps.json";
/// Each mod's settings, which it writes while playing.
const SMAPI_CONFIG: &str = "Mods/**/config.json";

pub struct Smapi;

/// SMAPI as a game's own loader: found among the profile's mods, wherever it was imported.
pub fn smapi_loader() -> Loader {
    Loader {
        kind: SMAPI_KIND.into(),
        source: None,
        inject: Inject::Args,
    }
}

impl LoaderKind for Smapi {
    fn kinds(&self) -> &'static [&'static str] {
        &[SMAPI_KIND]
    }

    fn name(&self) -> &'static str {
        "SMAPI"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        &[SMAPI_MODS_DIR]
    }

    /// A `Mods/` folder keeps its place; anything else is a mod in its own folder there.
    /// SMAPI finds each mod by its `manifest.json`, in subfolders too, so a mod's own folders
    /// can stay as they are.
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![rule("Mods/**", "Mods/"), rule("**", "Mods/{mod}/")]
    }

    fn config(&self) -> Option<&'static str> {
        Some(SMAPI_CONFIG)
    }
}
