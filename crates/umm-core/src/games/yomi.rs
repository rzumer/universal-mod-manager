//! Your Only Move Is HUSTLE: it loads mods only with its "mods enabled" setting on
//! (`modsEnabled` in `modded.json`, in its user folder), which it reads when it starts. UMM
//! turns it on while mods are deployed, and back off afterwards unless it was on already or
//! changed meanwhile (see `umm_deploy::Op::IniSet`).

use crate::games::GameIntegration;
use std::path::Path;
use umm_gamedef::{GameDef, IniSetting, SettingFormat};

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

impl GameIntegration for Yomi {}

impl umm_gamedef::GameKind for Yomi {
    fn key(&self) -> &'static str {
        "yomi"
    }

    fn recognise(&self, _root: &Path, exes: &[String]) -> Option<umm_gamedef::Recognised> {
        umm_gamedef::kind::has_top_exe(exes, EXE).then(|| umm_gamedef::Recognised {
            key: "yomi",
            label: None,
            exe: Some(EXE.to_string()),
            own_mods: Some(umm_gamedef::BUILT_IN_MODS),
        })
    }

    fn shape(
        &self,
        _root: &Path,
        _found: &umm_gamedef::steam::Inspection,
        _exe: &str,
        _setup: umm_gamedef::LoaderSetup,
    ) -> umm_gamedef::Shape {
        umm_gamedef::Shape {
            notes: vec![umm_gamedef::steam::Note::new(
                "ini",
                "Your Only Move Is HUSTLE: its \"mods enabled\" setting is turned on while \
                 deployed",
            )],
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
