//! CD Projekt RED's games: Cyberpunk 2077 and The Witcher 3. Their mods are mostly laid out
//! from the game folder, which keeps its path; these send what comes loose where each game
//! reads it.
//!
//! Cyberpunk 2077: `.archive` and ArchiveXL `.xl` files go to `archive/pc/mod/`, redscript
//! `.reds` files to `r6/scripts/<mod>/`, TweakXL tweaks to `r6/tweaks/`. Its REDmod mods
//! (`mods/<mod>/info.json`) need REDmod's own deploy, which UMM does not run.
//!
//! The Witcher 3: a mod is a `mod<Name>/` folder (with `content/` in it) in `mods/`, and a DLC
//! a `dlc<Name>/` folder in `dlc/`. Two mods changing the same script need Script Merger,
//! which UMM does not run either.

use crate::games::GameIntegration;
use std::path::Path;
use umm_gamedef::kind::{has_file_ci, rule};
use umm_gamedef::steam::{Inspection, Note};
use umm_gamedef::{GameDef, GameKind, InstallRule, LoaderSetup, Recognised, Shape};

pub(crate) struct Cyberpunk;
pub(crate) struct Witcher3;

const CYBERPUNK_EXE: &str = "bin/x64/Cyberpunk2077.exe";
const CYBERPUNK_APP: u32 = 1091500;
/// The Witcher 3's exe: DirectX 11's, and the next-gen update's DirectX 12 one.
const WITCHER_EXES: &[&str] = &["bin/x64/witcher3.exe", "bin/x64_dx12/witcher3.exe"];
const WITCHER_APP: u32 = 292030;

fn cyberpunk_rules() -> Vec<InstallRule> {
    vec![
        rule("*.archive", "archive/pc/mod/"),
        rule("*.xl", "archive/pc/mod/"),
        rule("*.reds", "r6/scripts/{mod}/"),
        rule("*.yaml", "r6/tweaks/"),
        rule("*.yml", "r6/tweaks/"),
        rule("**", ""),
    ]
}

fn witcher_rules() -> Vec<InstallRule> {
    vec![
        // Already where they go.
        rule("mods/**", "mods/"),
        rule("dlc/**", "dlc/"),
        rule("bin/**", "bin/"),
        // A mod's or DLC's own folder, on its own.
        rule("mod*/**", "mods/"),
        rule("dlc*/**", "dlc/"),
        rule("**", ""),
    ]
}

/// Whether a definition launches one of these exes, or is the Steam app.
fn is(def: &GameDef, exes: &[&str], app: u32) -> bool {
    def.detect.steam_app_id == Some(app)
        || def.launch.as_ref().is_some_and(|l| {
            exes.iter()
                .any(|e| l.exe.replace('\\', "/").eq_ignore_ascii_case(e))
        })
}

/// Cyberpunk 2077's own top folders, which mods laid out from the game folder start with.
const CYBERPUNK_TOPS: &[&str] = &["archive", "bin", "r6", "red4ext", "engine", "mods"];

impl GameIntegration for Cyberpunk {
    /// A mod laid out from the game folder starts where the game's own folders do, below any
    /// wrapper folders; a mod of loose files is left to the general suggestion.
    fn mod_root(
        &self,
        rels: &[umm_gamedef::RelPath],
        _def: &umm_gamedef::CompiledDef,
    ) -> Option<Option<umm_store::Placement>> {
        let root = rels
            .iter()
            .filter_map(|r| {
                let comps: Vec<&str> = r.components().collect();
                // A folder of the game's, with something in it (not a file named so).
                let i = comps[..comps.len().saturating_sub(1)]
                    .iter()
                    .position(|c| CYBERPUNK_TOPS.iter().any(|t| c.eq_ignore_ascii_case(t)))?;
                Some(comps[..i].join("/"))
            })
            .min_by_key(|r| {
                (
                    r.matches('/').count() + usize::from(!r.is_empty()),
                    r.clone(),
                )
            })?;
        Some((!root.is_empty()).then(|| umm_store::Placement {
            root,
            ..Default::default()
        }))
    }
}

impl GameIntegration for Witcher3 {
    /// A mod's files start where its `mod<Name>/content/` (or `dlc<Name>/content/`) folder is:
    /// the folder holding that one, which wrapper folders are taken off down to. Without this,
    /// the mod's own folder would be taken for a wrapper and its `content/` would land in the
    /// game's own.
    fn mod_root(
        &self,
        rels: &[umm_gamedef::RelPath],
        _def: &umm_gamedef::CompiledDef,
    ) -> Option<Option<umm_store::Placement>> {
        let starts = |c: &str, p: &str| c.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p));
        let root = rels
            .iter()
            .filter_map(|r| {
                let comps: Vec<&str> = r.components().collect();
                let i = comps.windows(2).position(|w| {
                    (starts(w[0], "mod") || starts(w[0], "dlc"))
                        && w[0].len() > 3
                        && w[1].eq_ignore_ascii_case("content")
                })?;
                // Already in the game's `mods/` or `dlc/`: laid out from the game folder.
                let base = match i {
                    0 => 0,
                    _ if comps[i - 1].eq_ignore_ascii_case("mods")
                        || comps[i - 1].eq_ignore_ascii_case("dlc") =>
                    {
                        i - 1
                    }
                    _ => i,
                };
                Some(comps[..base].join("/"))
            })
            .min_by_key(|r| {
                (
                    r.matches('/').count() + usize::from(!r.is_empty()),
                    r.clone(),
                )
            })?;
        Some((!root.is_empty()).then(|| umm_store::Placement {
            root,
            ..Default::default()
        }))
    }
}

impl GameKind for Cyberpunk {
    fn key(&self) -> &'static str {
        "cyberpunk"
    }

    fn recognise(&self, root: &Path, _exes: &[String]) -> Option<Recognised> {
        has_file_ci(root, CYBERPUNK_EXE).then(|| Recognised {
            key: "cyberpunk",
            label: Some("REDengine 4"),
            exe: Some(CYBERPUNK_EXE.into()),
            own_mods: None,
        })
    }

    fn shape(&self, _root: &Path, _found: &Inspection, _exe: &str, setup: LoaderSetup) -> Shape {
        if setup != LoaderSetup::Generic {
            return Shape::default();
        }
        Shape {
            notes: vec![Note::new(
                "cyberpunk",
                "Cyberpunk 2077: mods laid out from the game folder keep their paths; loose \
                 .archive and .xl files go to archive/pc/mod/, .reds scripts to r6/scripts/ and \
                 TweakXL tweaks to r6/tweaks/. REDmod mods (in mods/) need REDmod's own deploy, \
                 which UMM does not run.",
            )],
            install: cyberpunk_rules(),
            ..Default::default()
        }
    }

    fn applies(&self, def: &GameDef) -> bool {
        is(def, &[CYBERPUNK_EXE], CYBERPUNK_APP)
    }

    fn own_mods(&self) -> Option<&'static str> {
        None
    }

    fn own_rules(&self, _def: &GameDef) -> Vec<InstallRule> {
        cyberpunk_rules()
    }
}

impl GameKind for Witcher3 {
    fn key(&self) -> &'static str {
        "witcher3"
    }

    fn recognise(&self, root: &Path, _exes: &[String]) -> Option<Recognised> {
        let exe = WITCHER_EXES.iter().find(|e| has_file_ci(root, e))?;
        Some(Recognised {
            key: "witcher3",
            label: Some("REDengine 3"),
            exe: Some(exe.to_string()),
            own_mods: None,
        })
    }

    fn shape(&self, _root: &Path, _found: &Inspection, _exe: &str, setup: LoaderSetup) -> Shape {
        if setup != LoaderSetup::Generic {
            return Shape::default();
        }
        Shape {
            notes: vec![Note::new(
                "witcher3",
                "The Witcher 3: each mod's mod<Name> folder goes to mods/ and each dlc<Name> \
                 folder to dlc/. When two mods change the same script, merge them with Script \
                 Merger, which UMM does not run.",
            )],
            install: witcher_rules(),
            ..Default::default()
        }
    }

    fn applies(&self, def: &GameDef) -> bool {
        is(def, WITCHER_EXES, WITCHER_APP)
    }

    fn own_mods(&self) -> Option<&'static str> {
        None
    }

    fn own_rules(&self, _def: &GameDef) -> Vec<InstallRule> {
        witcher_rules()
    }
}
