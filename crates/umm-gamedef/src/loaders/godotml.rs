//! The Godot Mod Loader (GodotML), which Brotato and Dome Keeper ship built in, given its mod
//! folder as a launch argument.

use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kind for the Godot Mod Loader.
pub const GODOTML_KIND: &str = "godotml";
/// Where GodotML loads mod zips from, in the runtime folder; the flags pointing it there and
/// turning mods on (games may need `--enable-mods`).
pub const GODOTML_MODS_DIR: &str = "mods";
pub const GODOTML_ENABLE_FLAG: &str = "--enable-mods";
pub const GODOTML_MODS_FLAG: &str = "--mods-path";
/// The loader's own files from its Thunderstore package, kept in the runtime folder: games
/// that have it built in do not use them.
pub const GODOTML_LOADER_DIR: &str = "addons";
/// What a game's project settings say when GodotML is built in (its autoload).
pub const GODOTML_AUTOLOAD: &str = "res://addons/mod_loader/mod_loader.gd";

pub struct GodotML;

impl LoaderKind for GodotML {
    fn kinds(&self) -> &'static [&'static str] {
        &[GODOTML_KIND]
    }

    fn name(&self) -> &'static str {
        "Godot Mod Loader"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        &[GODOTML_MODS_DIR, GODOTML_LOADER_DIR]
    }

    /// The loader reads mods as zips, so zips go to `mods/`. Anything else keeps its path.
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![
            rule("mods/**", "mods/"),
            rule("*.zip", "mods/"),
            rule("**", ""),
        ]
    }

    // Its configs are in the game's user folder, outside UMM's.
}
