//! Thunderstore's unreal-shimloader: RE-UE4SS behind a `dwmapi.dll` proxy, given its folders
//! as launch arguments.

use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kind for Shimloader.
pub const SHIMLOADER_KIND: &str = "shimloader";

/// Shimloader's folder in the runtime folder, and the launch flags pointing it at each of its
/// parts there (the mod, pak, config and overlay folders it maps into the game).
pub const SHIMLOADER_DIR: &str = "shimloader";
/// Shimloader's mod folder, which stands in for UE4SS's `Mods/`.
pub const SHIMLOADER_MOD_DIR: &str = "shimloader/mod";
pub const SHIMLOADER_DIRS: &[(&str, &str)] = &[
    ("--mod-dir", SHIMLOADER_MOD_DIR),
    ("--pak-dir", "shimloader/pak"),
    ("--cfg-dir", "shimloader/cfg"),
    ("--overlay-dir", "shimloader/overlay"),
];
const SHIMLOADER_CONFIG: &str = "shimloader/cfg/**";

pub struct Shimloader;

impl LoaderKind for Shimloader {
    fn kinds(&self) -> &'static [&'static str] {
        &[SHIMLOADER_KIND]
    }

    fn name(&self) -> &'static str {
        "Shimloader"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        &[SHIMLOADER_DIR]
    }

    /// Paks go to the pak folder, anything else to the mod folder, where UE4SS wants one
    /// folder per mod.
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![
            rule("shimloader/**", "shimloader/"),
            rule("*.pak", "shimloader/pak/{mod}/"),
            rule("*.utoc", "shimloader/pak/{mod}/"),
            rule("*.ucas", "shimloader/pak/{mod}/"),
            rule("**", "shimloader/mod/"),
        ]
    }

    fn config(&self) -> Option<&'static str> {
        Some(SHIMLOADER_CONFIG)
    }
}
