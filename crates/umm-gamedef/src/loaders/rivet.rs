//! Rivet (Scrap Mechanic), given its loader, mod folder and log as launch arguments.

use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kind for Rivet.
pub const RIVET_KIND: &str = "rivet";
/// Its proxy, which reads `Rivet.ini` beside it in the game folder; its folder (the loader and
/// the mods) in the runtime folder, and the flags pointing it there (each one argument, then
/// the value).
pub const RIVET_PROXY: &str = "version.dll";
pub const RIVET_DIR: &str = "Rivet";
pub const RIVET_LOADER: &str = "Rivet/Loader.dll";
pub const RIVET_MODS_DIR: &str = "Rivet/Mods";
/// Its log, written in the game folder unless told otherwise.
pub const RIVET_LOG: &str = "Rivet/rivet.log";
pub const RIVET_FLAGS: [&str; 4] = [
    "-rivetEnable",
    "-rivetTarget",
    "-rivetDirectory",
    "-rivetLog",
];

pub struct Rivet;

impl LoaderKind for Rivet {
    fn kinds(&self) -> &'static [&'static str] {
        &[RIVET_KIND]
    }

    fn name(&self) -> &'static str {
        "Rivet"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        &[RIVET_DIR]
    }

    /// Its proxy and `Rivet.ini` keep their place at the game folder's root, its folder keeps
    /// its place, a `Mods/` folder goes into it, and anything else is a mod in its own folder
    /// there.
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![
            rule("version.dll", ""),
            rule("Rivet.ini", ""),
            rule("Rivet/**", "Rivet/"),
            rule("Mods/**", "Rivet/Mods/"),
            rule("**", "Rivet/Mods/{mod}/"),
        ]
    }

    // `Rivet.ini` is an ini, which the definition already copies.
}
