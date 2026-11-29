//! Lovely, the LÖVE injector Balatro mods use, given its mod folder as a launch argument.

use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kind for Lovely.
pub const LOVELY_KIND: &str = "lovely";
/// Lovely's mod folder in the runtime folder, and the flag pointing it there.
pub const LOVELY_DIR: &str = "mods";
pub const LOVELY_MOD_DIR_FLAG: &str = "--mod-dir";
/// Lovely's proxy DLLs: `version.dll` up to 0.9, `winmm.dll` from 0.10.
pub const LOVELY_PROXIES: &[&str] = &["version.dll", "winmm.dll"];
const LOVELY_CONFIG: &str = "mods/lovely/**";

pub struct Lovely;

impl LoaderKind for Lovely {
    fn kinds(&self) -> &'static [&'static str] {
        &[LOVELY_KIND]
    }

    fn name(&self) -> &'static str {
        "Lovely"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        &[LOVELY_DIR]
    }

    /// Lovely's own proxy stays at the game folder's root, its `lovely/` folder goes to
    /// `mods/lovely/`, and anything else is a mod in its own folder under `mods/` (Lovely
    /// requires that).
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![
            rule("version.dll", ""),
            rule("winmm.dll", ""),
            rule("lovely/**", "mods/lovely/"),
            rule("mods/**", "mods/"),
            rule("**", "mods/{mod}/"),
        ]
    }

    fn config(&self) -> Option<&'static str> {
        Some(LOVELY_CONFIG)
    }
}
