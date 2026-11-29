//! MelonLoader, given its base folder as a launch argument.

use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kinds for MelonLoader. Thunderstore lists two: `melonloader`, whose mods follow the
/// game's install rules, and `recursive-melonloader` (MelonLoader 0.7 and later), which puts
/// each mod in its own folder under `Mods/`. Both start the same way.
pub const MELONLOADER_KIND: &str = "melonloader";
pub const RECURSIVE_MELONLOADER_KIND: &str = "recursive-melonloader";

/// Whether a loader kind is MelonLoader, either layout.
pub fn is_melonloader(kind: &str) -> bool {
    kind == MELONLOADER_KIND || kind == RECURSIVE_MELONLOADER_KIND
}

/// MelonLoader's folders, which `--melonloader.basedir` moves to the runtime folder.
pub const MELONLOADER_DIRS: &[&str] = &["MelonLoader", "Mods", "Plugins", "UserData", "UserLibs"];
/// MelonLoader's launch flags: its base folder, and forcing IL2CPP assemblies to be
/// generated again (needed while the base folder has none yet).
pub const MELONLOADER_BASEDIR_FLAG: &str = "--melonloader.basedir";
pub const MELONLOADER_REGENERATE_FLAG: &str = "--melonloader.agfregenerate";
/// Files whose presence in the base folder means the game's assemblies were generated
/// (MelonLoader 0.5, then 0.6 and later).
pub const MELONLOADER_GENERATED: &[&str] = &[
    "MelonLoader/Managed/Assembly-CSharp.dll",
    "MelonLoader/Il2CppAssemblies/Assembly-CSharp.dll",
];
const MELONLOADER_CONFIG: &str = "UserData/**";

pub struct MelonLoader;

impl LoaderKind for MelonLoader {
    fn kinds(&self) -> &'static [&'static str] {
        &[MELONLOADER_KIND, RECURSIVE_MELONLOADER_KIND]
    }

    fn name(&self) -> &'static str {
        "MelonLoader"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        MELONLOADER_DIRS
    }

    /// MelonLoader's own folders keep their place, a loose DLL is a mod. With the recursive
    /// kind (MelonLoader 0.7 and later), each mod gets its own folder under `Mods/`.
    fn install_rules(&self, kind: &str) -> Vec<InstallRule> {
        let mods = if kind == RECURSIVE_MELONLOADER_KIND {
            "Mods/{mod}/"
        } else {
            "Mods/"
        };
        vec![
            rule("Mods/**", mods),
            rule("Plugins/**", "Plugins/"),
            rule("UserData/**", "UserData/"),
            rule("UserLibs/**", "UserLibs/"),
            rule("MelonLoader/**", "MelonLoader/"),
            rule("*.dll", mods),
            rule("**", ""),
        ]
    }

    fn config(&self) -> Option<&'static str> {
        Some(MELONLOADER_CONFIG)
    }

    /// MelonLoader 0.7 is the first to load mods from their own folders.
    fn min_version(&self, kind: &str) -> Option<&'static str> {
        (kind == RECURSIVE_MELONLOADER_KIND).then_some("0.7.0")
    }
}
