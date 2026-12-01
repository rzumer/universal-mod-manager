//! Stardew Valley: its mods are SMAPI's, a folder each in `Mods/` (see
//! [`crate::loaders`]'s SMAPI), so its generic setup is SMAPI, imported as a mod.

use crate::games::GameIntegration;
use std::path::Path;
use umm_gamedef::kind::{has_file_ci, has_top_exe};
use umm_gamedef::loaders::smapi::{smapi_loader, Smapi};
use umm_gamedef::steam::{Inspection, Note};
use umm_gamedef::{
    GameDef, GameKind, InstallRule, Loader, LoaderKind, LoaderSetup, Recognised, Shape, SMAPI_KIND,
};

pub(crate) struct Stardew;

const STEAM_APP: u32 = 413150;
const EXE: &str = "Stardew Valley.exe";
/// The game itself, beside its exe on every system (1.5.5 and later).
const DLL: &str = "Stardew Valley.dll";

impl GameIntegration for Stardew {}

impl GameKind for Stardew {
    fn key(&self) -> &'static str {
        "stardew"
    }

    fn recognise(&self, root: &Path, exes: &[String]) -> Option<Recognised> {
        (has_top_exe(exes, EXE) || has_file_ci(root, DLL))
            .then_some(self.recognised(Some("MonoGame"), None))
    }

    fn shape(&self, _root: &Path, _found: &Inspection, _exe: &str, setup: LoaderSetup) -> Shape {
        if setup != LoaderSetup::Generic {
            return Shape::default();
        }
        Shape {
            notes: vec![Note::new(
                "smapi",
                "Needs SMAPI: import its installer (Nexus Mods or smapi.io) as a mod; UMM starts \
                 the game through it. Mods stay with the profile",
            )],
            install: Smapi.install_rules(SMAPI_KIND),
            loader: Some(smapi_loader()),
            ..Default::default()
        }
    }

    /// By its loader, or its Steam app.
    fn applies(&self, def: &GameDef) -> bool {
        def.loader.as_ref().is_some_and(|l| l.kind == SMAPI_KIND)
            || def.detect.steam_app_id == Some(STEAM_APP)
    }

    /// SMAPI, which the user imports as a mod.
    fn own_mods(&self) -> Option<&'static str> {
        static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        Some(NAME.get_or_init(|| umm_gamedef::with_own_pack(Smapi.name())))
    }

    fn own_help(&self) -> &'static str {
        "SMAPI loads the mods: import its installer (Nexus Mods or smapi.io) as a mod, and UMM starts the game through it."
    }

    fn own_rules(&self, _def: &GameDef) -> Vec<InstallRule> {
        Smapi.install_rules(SMAPI_KIND)
    }

    fn own_loader(&self) -> Option<Loader> {
        Some(smapi_loader())
    }
}
