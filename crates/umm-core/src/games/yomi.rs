//! Your Only Move Is HUSTLE: it loads mods only with its "mods enabled" setting on
//! (`modsEnabled` in `modded.json`, in its user folder), which it reads when it starts. UMM
//! turns it on while mods are deployed, and back off afterwards unless it was on already or
//! changed meanwhile (see `umm_deploy::Op::IniSet`).
//!
//! It loads each file in its `mods` folder as a zip, as packed: never an unpacked folder. In
//! the zip, a mod is a folder at the top holding its `_metadata` and `ModMain.gd`; the folder's
//! name is the mod's (its scripts' paths start with it). So each mod is deployed there as a
//! zip (see `crate::zipmods`), starting above that folder.

use crate::games::GameIntegration;
use std::path::Path;
use umm_gamedef::{GameDef, IniSetting, RelPath, SettingFormat};

pub(crate) struct Yomi;

/// Its exe, at the top of its folder.
const EXE: &str = "YourOnlyMoveIsHUSTLE.exe";

/// Its setting that turns mods on, created when the game has not written it yet.
pub fn mods_enabled() -> IniSetting {
    IniSetting {
        file: "%APPDATA%/YourOnlyMoveIsHUSTLE/modded.json".into(),
        format: SettingFormat::Json,
        section: String::new(),
        key: "modsEnabled".into(),
        value: "true".into(),
        create: true,
    }
}

impl GameIntegration for Yomi {
    fn zip_mods(&self) -> Option<&'static str> {
        Some("mods")
    }

    /// Above the folder holding the mod's `_metadata` (the shallowest), which the game wants
    /// at the top of the zip: wrapper folders some archives add stay out.
    fn zip_root(&self, rels: &[RelPath]) -> Option<String> {
        rels.iter()
            .filter(|r| {
                r.file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("_metadata"))
            })
            .filter_map(|r| r.parent())
            .filter(|d| !d.is_root())
            .min_by_key(|d| d.depth())
            .and_then(|d| d.parent())
            .map(|above| above.as_str().to_string())
    }
}

impl umm_gamedef::GameKind for Yomi {
    fn key(&self) -> &'static str {
        "yomi"
    }

    fn recognise(&self, _root: &Path, exes: &[String]) -> Option<umm_gamedef::Recognised> {
        umm_gamedef::kind::has_top_exe(exes, EXE)
            .then(|| self.recognised(None, Some(EXE.to_string())))
    }

    fn shape(
        &self,
        _root: &Path,
        _found: &umm_gamedef::steam::Inspection,
        _exe: &str,
        _setup: umm_gamedef::LoaderSetup,
    ) -> umm_gamedef::Shape {
        umm_gamedef::Shape {
            notes: vec![
                umm_gamedef::steam::Note::new(
                    "ini",
                    "Your Only Move Is HUSTLE: its \"mods enabled\" setting is turned on while \
                     deployed",
                ),
                umm_gamedef::steam::Note::new(
                    "zips",
                    "Your Only Move Is HUSTLE: each mod is deployed as a zip in its mods folder",
                ),
            ],
            ini: vec![mods_enabled()],
            ..Default::default()
        }
    }

    /// By the exe it starts.
    fn applies(&self, def: &GameDef) -> bool {
        def.launch.as_ref().is_some_and(|l| {
            l.exe
                .rsplit(['/', '\\'])
                .next()
                .is_some_and(|e| e.eq_ignore_ascii_case(EXE))
        })
    }
}
