//! GDWeave, the Godot loader WEBFISHING mods use, given its folder as a launch argument.

use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kind for GDWeave.
pub const GDWEAVE_KIND: &str = "gdweave";
/// GDWeave's folder (its core, mods, configs and log) in the runtime folder, and the flag
/// pointing it there (`--gdweave-folder-override=<folder>`, one argument).
pub const GDWEAVE_DIR: &str = "GDWeave";
pub const GDWEAVE_FOLDER_FLAG: &str = "--gdweave-folder-override=";
/// GDWeave's proxy DLL.
pub const GDWEAVE_PROXY: &str = "winmm.dll";
const GDWEAVE_CONFIG: &str = "GDWeave/configs/**";

pub struct GDWeave;

impl LoaderKind for GDWeave {
    fn kinds(&self) -> &'static [&'static str] {
        &[GDWEAVE_KIND]
    }

    fn name(&self) -> &'static str {
        "GDWeave"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        &[GDWEAVE_DIR]
    }

    /// GDWeave's proxy stays at the game folder's root and its own folder keeps its place;
    /// anything else is a mod in its own folder under `GDWeave/mods/` (GDWeave reads one
    /// folder per mod).
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![
            rule("winmm.dll", ""),
            rule("GDWeave/**", "GDWeave/"),
            rule("mods/**", "GDWeave/mods/"),
            rule("**", "GDWeave/mods/{mod}/"),
        ]
    }

    fn config(&self) -> Option<&'static str> {
        Some(GDWEAVE_CONFIG)
    }
}
