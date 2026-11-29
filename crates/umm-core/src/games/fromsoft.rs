//! FromSoftware's games me3 runs: Elden Ring and Nightreign, Dark Souls III, Sekiro and
//! Armored Core VI. Their mods are me3's (see [`crate::loaders`]' me3): loose files that
//! replace the game's packed ones, and DLLs. me3 is installed on the system, not a mod; UMM
//! keeps the mods in each profile's runtime folder and writes the profile me3 starts the game
//! with, so the game folder is left alone. Mods made for Mod Engine 2 work as they are.

use crate::games::GameIntegration;
use std::path::Path;
use umm_gamedef::kind::has_file_ci;
use umm_gamedef::loaders::me3::{me3_loader, Me3};
use umm_gamedef::steam::{Inspection, Note};
use umm_gamedef::{
    me3_game, CompiledDef, GameDef, GameKind, InstallRule, Loader, LoaderKind, LoaderSetup,
    Recognised, RelPath, Shape, ME3_GAMES, ME3_KIND,
};
use umm_store::Placement;

pub(crate) struct FromSoft;

/// Where a mod's files start: a Mod Engine 2 `mod/` folder, the game's `regulation.bin`, or
/// one of its data folders (laid out as in its packed data).
const MARKS: &[&str] = &[
    "mod", "action", "chr", "event", "map", "menu", "msg", "param", "parts", "sfx", "sound",
];

impl GameIntegration for FromSoft {
    /// Loose files start at the folder holding `mod/`, `regulation.bin` or one of the game's
    /// data folders, below any wrapper folders; a DLL mod's at the folder of its DLL, which
    /// its settings are beside.
    fn mod_root(&self, rels: &[RelPath], _def: &CompiledDef) -> Option<Option<Placement>> {
        let shallowest = |roots: Vec<String>| {
            roots.into_iter().min_by_key(|r| {
                (
                    r.matches('/').count() + usize::from(!r.is_empty()),
                    r.clone(),
                )
            })
        };
        let loose = rels.iter().filter_map(|r| {
            let comps: Vec<&str> = r.components().collect();
            let (last, dirs) = comps.split_last()?;
            let i = dirs
                .iter()
                .position(|c| MARKS.iter().any(|m| c.eq_ignore_ascii_case(m)))
                .or_else(|| {
                    last.eq_ignore_ascii_case("regulation.bin")
                        .then_some(dirs.len())
                })?;
            Some(comps[..i].join("/"))
        });
        let dlls = rels.iter().filter_map(|r| {
            let comps: Vec<&str> = r.components().collect();
            let (last, dirs) = comps.split_last()?;
            last.to_ascii_lowercase()
                .ends_with(".dll")
                .then(|| dirs.join("/"))
        });
        let root = shallowest(loose.collect()).or_else(|| shallowest(dlls.collect()))?;
        Some((!root.is_empty()).then(|| Placement {
            root,
            ..Default::default()
        }))
    }
}

impl GameKind for FromSoft {
    fn key(&self) -> &'static str {
        "fromsoft"
    }

    fn recognise(&self, root: &Path, _exes: &[String]) -> Option<Recognised> {
        let g = ME3_GAMES.iter().find(|g| has_file_ci(root, g.exe))?;
        Some(Recognised {
            key: "fromsoft",
            label: Some("FromSoftware"),
            exe: Some(g.exe.to_string()),
            own_mods: Some("me3"),
        })
    }

    fn shape(&self, _root: &Path, _found: &Inspection, _exe: &str, setup: LoaderSetup) -> Shape {
        if setup != LoaderSetup::Generic {
            return Shape::default();
        }
        Shape {
            notes: vec![Note::new(
                "me3",
                "Mods run with me3 (Mod Engine 3), which UMM starts the game with: install it \
                 from github.com/garyttierney/me3/releases. Loose files (a Mod Engine 2 mod \
                 folder, regulation.bin, the game's data folders) and DLL mods are kept with \
                 the profile rather than in the game folder. me3 keeps the game offline unless \
                 told otherwise.",
            )],
            install: Me3.install_rules(ME3_KIND),
            loader: Some(me3_loader()),
            ..Default::default()
        }
    }

    /// By its loader, or the game (its Steam app or exe).
    fn applies(&self, def: &GameDef) -> bool {
        def.loader.as_ref().is_some_and(|l| l.kind == ME3_KIND) || me3_game(def).is_some()
    }

    fn own_mods(&self) -> Option<&'static str> {
        Some("me3")
    }

    fn own_rules(&self, _def: &GameDef) -> Vec<InstallRule> {
        Me3.install_rules(ME3_KIND)
    }

    fn own_loader(&self) -> Option<Loader> {
        Some(me3_loader())
    }
}
