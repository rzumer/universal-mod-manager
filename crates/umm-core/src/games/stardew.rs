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
        (has_top_exe(exes, EXE) || has_file_ci(root, DLL)).then_some(Recognised {
            key: "stardew",
            label: Some("MonoGame"),
            exe: None,
            own_mods: Some("SMAPI"),
        })
    }

    fn shape(&self, _root: &Path, _found: &Inspection, _exe: &str, setup: LoaderSetup) -> Shape {
        if setup != LoaderSetup::Generic {
            return Shape::default();
        }
        Shape {
            notes: vec![Note::new(
                "smapi",
                "Stardew Valley: mods are SMAPI's. Add SMAPI itself as a mod (its installer from \
                 Nexus Mods or smapi.io, as downloaded): UMM puts it in the game folder while mods \
                 are deployed and starts the game through it. Each mod gets a folder of its own, \
                 kept with the profile rather than in the game's Mods folder.",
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

    fn own_mods(&self) -> Option<&'static str> {
        Some("SMAPI")
    }

    fn own_rules(&self, _def: &GameDef) -> Vec<InstallRule> {
        Smapi.install_rules(SMAPI_KIND)
    }

    fn own_loader(&self) -> Option<Loader> {
        Some(smapi_loader())
    }
}
