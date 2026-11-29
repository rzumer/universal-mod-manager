//! BepInEx, any version, started by Unity Doorstop.

use super::doorstop::{DoorstopLoader, DoorstopTarget};
use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kind for BepInEx, any version.
pub const BEPINEX_KIND: &str = "bepinex";
pub const BEPINEX_CONFIG: &str = "BepInEx/config/**";

pub struct BepInEx;

/// Install rules for BepInEx mods that are not already laid out for the game.
pub fn bepinex_rules() -> Vec<InstallRule> {
    vec![
        rule("BepInEx/**", "BepInEx/"),
        rule("plugins/**", "BepInEx/plugins/{mod}/"),
        rule("patchers/**", "BepInEx/patchers/{mod}/"),
        rule("config/**", "BepInEx/config/"),
        rule("*.dll", "BepInEx/plugins/{mod}/"),
        rule("**", ""),
    ]
}

const DOORSTOP: DoorstopLoader = DoorstopLoader {
    runtime_dirs: &["BepInEx", "dotnet"],
    builds: &[
        DoorstopTarget::V5,
        DoorstopTarget::V6Mono,
        DoorstopTarget::V6Il2cpp,
    ],
    name: "BepInEx pack",
};

impl LoaderKind for BepInEx {
    fn kinds(&self) -> &'static [&'static str] {
        &[BEPINEX_KIND]
    }

    fn name(&self) -> &'static str {
        "BepInEx"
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

    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        bepinex_rules()
    }

    fn config(&self) -> Option<&'static str> {
        Some(BEPINEX_CONFIG)
    }
}
