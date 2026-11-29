//! BepisLoader (Resonite): BepInEx for the game's .NET process, started by a `hostfxr.dll`
//! hook, and BepInEx for its Unity renderer, started by Doorstop.

use super::bepinex::{bepinex_rules, BEPINEX_CONFIG};
use super::LoaderKind;
use crate::{Inject, InstallRule};

/// Loader kind for BepisLoader.
pub const BEPISLOADER_KIND: &str = "bepisloader";
/// The hook, in the game folder; BepInEx for each process, in the runtime folder (the
/// renderer's under `Renderer/`, which r2modman never copies into the game either).
pub const BEPISLOADER_HOOK: &str = "hostfxr.dll";
pub const BEPISLOADER_DIRS: &[&str] = &["BepInEx", "Renderer"];
pub const BEPISLOADER_ENABLE_FLAG: &str = "--hookfxr-enable";
pub const BEPISLOADER_TARGET_FLAG: &str = "--bepinex-target";
/// The renderer's BepInEx preloaders Doorstop can load (BepInEx 6, then 5).
pub const BEPISLOADER_RENDERER_PRELOADERS: &[&str] = &[
    "Renderer/BepInEx/core/BepInEx.Unity.Mono.Preloader.dll",
    "Renderer/BepInEx/core/BepInEx.Preloader.dll",
];
/// Loader packages that come with a game's loader rather than replacing it: Resonite's
/// renderer BepInEx, beside BepisLoader. Laid out like a loader package, but never the game's
/// one loader.
pub const COMPANION_LOADER_PACKAGES: &[&str] = &["ResoniteModding-BepInExRenderer"];

/// Whether `Owner-Name` is a companion loader package (see [`COMPANION_LOADER_PACKAGES`]).
pub fn is_companion_loader(full_name: &str) -> bool {
    COMPANION_LOADER_PACKAGES
        .iter()
        .any(|p| p.eq_ignore_ascii_case(full_name))
}

pub struct BepisLoader;

impl LoaderKind for BepisLoader {
    fn kinds(&self) -> &'static [&'static str] {
        &[BEPISLOADER_KIND]
    }

    fn name(&self) -> &'static str {
        "BepisLoader"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        BEPISLOADER_DIRS
    }

    /// BepInEx plugins, for the main process.
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        bepinex_rules()
    }

    fn config(&self) -> Option<&'static str> {
        Some(BEPINEX_CONFIG)
    }
}
