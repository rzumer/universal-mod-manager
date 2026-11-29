//! Northstar (Titanfall 2), given its profile folder as a launch argument.

use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kind for Northstar.
pub const NORTHSTAR_KIND: &str = "northstar";
/// Its profile folder (`Northstar.dll`, mods, plugins, saves) in the runtime folder, and the
/// flags starting it from there (`-profile=<folder>`, one argument).
pub const NORTHSTAR_DIR: &str = "R2Northstar";
pub const NORTHSTAR_FLAG: &str = "-northstar";
pub const NORTHSTAR_PROFILE_FLAG: &str = "-profile=";
/// The files that must be in the profile for Northstar to start: its proxy, which the game
/// loads, and the DLL the proxy loads from the profile.
pub const NORTHSTAR_PROXY: &str = "bin/x64_retail/wsock32.dll";
pub const NORTHSTAR_DLL: &str = "R2Northstar/Northstar.dll";

pub struct Northstar;

impl LoaderKind for Northstar {
    fn kinds(&self) -> &'static [&'static str] {
        &[NORTHSTAR_KIND]
    }

    fn name(&self) -> &'static str {
        "Northstar"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        &[NORTHSTAR_DIR]
    }

    /// Its profile folder keeps its place, a `mods/` folder goes into it, and anything else
    /// is a mod in its own folder under `R2Northstar/mods/` (Northstar reads one folder per
    /// mod, with its `mod.json`).
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![
            rule("R2Northstar/**", "R2Northstar/"),
            rule("mods/**", "R2Northstar/mods/"),
            rule("**", "R2Northstar/mods/{mod}/"),
        ]
    }

    // Its saves and settings are written in the runtime folder.
}
