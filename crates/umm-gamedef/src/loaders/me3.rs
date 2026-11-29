//! me3 (Mod Engine 3), FromSoftware games' mod loader, which took over from Mod Engine 2: its
//! own program, installed once on the system, starts the game with a profile (a `.me3` file)
//! naming the folders of loose files it serves in place of the game's packed ones and the
//! DLLs it loads. UMM keeps both in each profile's runtime folder and writes that profile, so
//! nothing goes in the game folder.

use super::LoaderKind;
use crate::kind::rule;
use crate::{GameDef, Inject, InstallRule, Loader};

/// Loader kind for me3.
pub const ME3_KIND: &str = "me3";
/// In the runtime folder: the loose files me3 serves (a package, as Mod Engine 2's `mod`
/// folder), and a folder per mod for the DLLs it loads (natives), with their settings.
pub const ME3_PACKAGE_DIR: &str = "mod";
pub const ME3_NATIVES_DIR: &str = "natives";
/// The profile UMM writes in the runtime folder.
pub const ME3_PROFILE: &str = "umm.me3";
/// A DLL mod's settings, which it may write while playing.
const ME3_CONFIG: &str = "natives/**/*.{ini,toml,json}";

/// The top folders of the games' packed data, which a mod's loose files replace.
const DATA_TOPS: &str = "{action,asset,chr,cutscene,event,expression,facegen,font,map,material,menu,movie,msg,obj,other,param,parts,script,sd,sfx,shader,sound}";

/// A game me3 starts.
pub struct Me3Game {
    /// Its id for me3's `--game`.
    pub id: &'static str,
    pub name: &'static str,
    /// Its exe, in its folder.
    pub exe: &'static str,
    pub steam_app_id: u32,
}

/// The games me3 supports.
pub const ME3_GAMES: &[Me3Game] = &[
    Me3Game {
        id: "eldenring",
        name: "Elden Ring",
        exe: "Game/eldenring.exe",
        steam_app_id: 1245620,
    },
    Me3Game {
        id: "nightreign",
        name: "Elden Ring Nightreign",
        exe: "Game/nightreign.exe",
        steam_app_id: 2622380,
    },
    Me3Game {
        id: "darksouls3",
        name: "Dark Souls III",
        exe: "Game/DarkSoulsIII.exe",
        steam_app_id: 374320,
    },
    Me3Game {
        id: "sekiro",
        name: "Sekiro: Shadows Die Twice",
        exe: "sekiro.exe",
        steam_app_id: 814380,
    },
    Me3Game {
        id: "armoredcore6",
        name: "Armored Core VI: Fires of Rubicon",
        exe: "Game/armoredcore6.exe",
        steam_app_id: 1888160,
    },
];

/// The me3 game a definition is: by its Steam app, or its exe.
pub fn me3_game(def: &GameDef) -> Option<&'static Me3Game> {
    ME3_GAMES.iter().find(|g| {
        def.detect.steam_app_id == Some(g.steam_app_id)
            || def
                .launch
                .as_ref()
                .is_some_and(|l| l.exe.replace('\\', "/").eq_ignore_ascii_case(g.exe))
    })
}

/// me3 as a game's own loader: installed on the system, not a mod.
pub fn me3_loader() -> Loader {
    Loader {
        kind: ME3_KIND.into(),
        source: None,
        inject: Inject::Args,
    }
}

pub struct Me3;

impl LoaderKind for Me3 {
    fn kinds(&self) -> &'static [&'static str] {
        &[ME3_KIND]
    }

    fn name(&self) -> &'static str {
        "me3"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        &[ME3_PACKAGE_DIR, ME3_NATIVES_DIR]
    }

    /// Loose files, in a Mod Engine 2 `mod/` folder or laid out as the game's data, go to the
    /// package; anything else (a DLL mod, with its settings) to a folder of the mod's own
    /// among the natives.
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![
            rule("mod/**", "mod/"),
            rule("regulation.bin", "mod/"),
            rule(&format!("{DATA_TOPS}/**"), "mod/"),
            rule("natives/**", "natives/{mod}/"),
            rule("**", "natives/{mod}/"),
        ]
    }

    fn config(&self) -> Option<&'static str> {
        Some(ME3_CONFIG)
    }
}
