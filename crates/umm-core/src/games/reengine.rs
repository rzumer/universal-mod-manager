//! Capcom's RE Engine games (Resident Evil 2 to Village and 4, Devil May Cry 5, Monster
//! Hunter Rise and Wilds, Street Fighter 6, Dragon's Dogma 2). Their mods run on REFramework,
//! imported as a mod: its `dinput8.dll` goes in the game folder, which the game loads (Proton
//! needs the DLL override UMM's launch notes give). Lua scripts go to
//! `reframework/autorun/`, its plugins to `reframework/plugins/`, and `natives/` folders (the
//! files Fluffy Mod Manager's mods replace) keep their paths, which REFramework's loose file
//! loader reads.

use crate::games::GameIntegration;
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::kind::{has_file_ci, rule};
use umm_gamedef::steam::{Inspection, Note};
use umm_gamedef::{
    CompiledDef, GameDef, GameKind, InstallRule, LoaderSetup, Recognised, RelPath, Shape,
};
use umm_store::{Placement, Profile};

pub(crate) struct ReEngine;

/// Each game's exe (at the top of its folder) and Steam app.
const GAMES: &[(&str, u32)] = &[
    ("re2.exe", 883710),
    ("re3.exe", 952060),
    ("re4.exe", 2050650),
    ("re7.exe", 418370),
    ("re8.exe", 1196590),
    ("DevilMayCry5.exe", 601150),
    ("MonsterHunterRise.exe", 1446780),
    ("MonsterHunterWilds.exe", 2246340),
    ("StreetFighter6.exe", 1364780),
    ("DD2.exe", 2054970),
];
/// The game's packed data, beside its exe: what makes it an RE Engine game.
const CHUNK: &str = "re_chunk_000.pak";
/// The folders REFramework and loose-file mods start at.
const TOPS: &[&str] = &["reframework", "natives"];
/// What comes in a mod's top folder that the game has no use for: Fluffy Mod Manager's
/// description and picture of a mod, and REFramework's VR runtimes, which its release notes
/// say to leave out unless playing in VR.
const LEFT_OUT: &[&str] = &["modinfo.ini", "openvr_api.dll", "openxr_loader.dll"];
const PICTURES: &[&str] = &[".png", ".jpg", ".jpeg", ".webp", ".bmp"];

fn rules() -> Vec<InstallRule> {
    vec![
        rule("dinput8.dll", ""),
        rule("reframework/**", "reframework/"),
        rule("natives/**", "natives/"),
        // A script mod's folders without REFramework's around them.
        rule("autorun/**", "reframework/autorun/"),
        rule("plugins/**", "reframework/plugins/"),
        rule("*.lua", "reframework/autorun/"),
        rule("**", ""),
    ]
}

impl GameIntegration for ReEngine {
    /// Leaves out what a mod's top folder has for Fluffy Mod Manager (its `modinfo.ini` and
    /// picture) and REFramework's VR runtimes.
    fn plan(
        &self,
        _s: &Session,
        _def: &CompiledDef,
        _profile: &Profile,
        plan: &mut Plan,
    ) -> Result<()> {
        plan.files.retain(|f| {
            if f.target.depth() != 1 {
                return true;
            }
            let name = f.target.as_str().to_ascii_lowercase();
            !LEFT_OUT.contains(&name.as_str()) && !PICTURES.iter().any(|p| name.ends_with(p))
        });
        Ok(())
    }

    /// A mod laid out from the game folder starts where `reframework/` or `natives/` is, below
    /// any wrapper folders (a Fluffy Mod Manager mod's own folder); loose scripts are left to
    /// the general suggestion.
    fn mod_root(&self, rels: &[RelPath], _def: &CompiledDef) -> Option<Option<Placement>> {
        let root = rels
            .iter()
            .filter_map(|r| {
                let comps: Vec<&str> = r.components().collect();
                let i = comps[..comps.len().saturating_sub(1)]
                    .iter()
                    .position(|c| TOPS.iter().any(|t| c.eq_ignore_ascii_case(t)))?;
                Some(comps[..i].join("/"))
            })
            .min_by_key(|r| {
                (
                    r.matches('/').count() + usize::from(!r.is_empty()),
                    r.clone(),
                )
            })?;
        Some((!root.is_empty()).then(|| Placement {
            root,
            ..Default::default()
        }))
    }
}

impl GameKind for ReEngine {
    fn key(&self) -> &'static str {
        "reengine"
    }

    fn recognise(&self, root: &Path, _exes: &[String]) -> Option<Recognised> {
        if !has_file_ci(root, CHUNK) {
            return None;
        }
        let (exe, _) = GAMES.iter().find(|(e, _)| has_file_ci(root, e))?;
        Some(self.recognised(Some("RE Engine"), Some(exe.to_string())))
    }

    fn shape(&self, _root: &Path, _found: &Inspection, _exe: &str, setup: LoaderSetup) -> Shape {
        if setup != LoaderSetup::Generic {
            return Shape::default();
        }
        Shape {
            notes: vec![Note::new(
                "reframework",
                "Needs REFramework: import this game's zip from its GitHub releases (e.g. \
                 MHRISE.zip) as a mod. Lua scripts go to reframework/autorun/; natives/ mods keep \
                 their paths (REFramework 1.5.5+)",
            )],
            install: rules(),
            ..Default::default()
        }
    }

    fn applies(&self, def: &GameDef) -> bool {
        def.detect
            .steam_app_id
            .is_some_and(|a| GAMES.iter().any(|(_, app)| *app == a))
            || def.launch.as_ref().is_some_and(|l| {
                GAMES
                    .iter()
                    .any(|(e, _)| l.exe.replace('\\', "/").eq_ignore_ascii_case(e))
            })
    }

    /// REFramework, which the user imports as a mod.
    fn own_mods(&self) -> Option<&'static str> {
        static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        Some(NAME.get_or_init(|| umm_gamedef::with_own_pack("REFramework")))
    }

    fn own_help(&self) -> &'static str {
        "REFramework loads the scripts: import this game's zip from its GitHub releases as a mod. Other mods go where the game reads them."
    }

    fn own_rules(&self, _def: &GameDef) -> Vec<InstallRule> {
        rules()
    }
}
