//! Unity Mod Manager (newman55's), started through Unity Doorstop.

use super::doorstop::{DoorstopLoader, DoorstopTarget};
use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kind for Unity Mod Manager.
pub const UMM_KIND: &str = "umm";
/// Its folder: `Core/` with the manager, `Mods/` with a folder per mod.
pub const UMM_DIR: &str = "UMM";
/// Unity Mod Manager's settings, and each mod's `Settings.xml`.
const UMM_CONFIG: &str = "UMM/**/*.xml";

pub struct UnityModManager;

const DOORSTOP: DoorstopLoader = DoorstopLoader {
    runtime_dirs: &[UMM_DIR],
    builds: &[DoorstopTarget::UnityModManager],
    name: "Unity Mod Manager",
};

impl LoaderKind for UnityModManager {
    fn kinds(&self) -> &'static [&'static str] {
        &[UMM_KIND]
    }

    fn name(&self) -> &'static str {
        "Unity Mod Manager"
    }

    fn inject(&self) -> Inject {
        Inject::Doorstop
    }

    fn doorstop(&self) -> Option<DoorstopLoader> {
        Some(DOORSTOP)
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        DOORSTOP.runtime_dirs
    }

    /// Its own folders keep their place, and anything else is a mod in its own folder under
    /// `UMM/Mods/` (Unity Mod Manager reads one folder per mod, with its `Info.json`).
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![
            rule("UMM/**", "UMM/"),
            rule("Mods/**", "UMM/Mods/"),
            rule("**", "UMM/Mods/{mod}/"),
        ]
    }

    fn config(&self) -> Option<&'static str> {
        Some(UMM_CONFIG)
    }
}
