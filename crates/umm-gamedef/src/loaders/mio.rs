//! The MIO Mod Loader (MIO: Memories in Orbit), given its mod and settings folders as launch
//! arguments.

use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kind for the MIO Mod Loader.
pub const MIO_KIND: &str = "mio";
/// Its proxy and its own folder, which it loads from the game's folder; the mods and their
/// settings, in the runtime folder, with the flags pointing it there (each one argument,
/// then the path).
pub const MIO_PROXY: &str = "winhttp.dll";
pub const MIO_LOADER: &str = "mio-mod-loader/MioModLoader.dll";
pub const MIO_MODS_DIR: &str = "mods";
pub const MIO_CONFIG_DIR: &str = "modconfig";
pub const MIO_MODS_FLAG: &str = "--mods-path";
pub const MIO_CONFIG_FLAG: &str = "--mods-config-path";
const MIO_CONFIG: &str = "modconfig/**";

pub struct Mio;

impl LoaderKind for Mio {
    fn kinds(&self) -> &'static [&'static str] {
        &[MIO_KIND]
    }

    fn name(&self) -> &'static str {
        "MIO Mod Loader"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        &[MIO_MODS_DIR, MIO_CONFIG_DIR]
    }

    /// The loader's proxy and folder keep their place at the game folder's root, a `mods/`
    /// folder stays one, and anything else is a mod in its own folder under `mods/` (the
    /// loader reads one folder per mod, with its `mod.json`).
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![
            rule("winhttp.dll", ""),
            rule("mio-mod-loader/**", "mio-mod-loader/"),
            rule("mods/**", "mods/"),
            rule("**", "mods/{mod}/"),
        ]
    }

    fn config(&self) -> Option<&'static str> {
        Some(MIO_CONFIG)
    }
}
