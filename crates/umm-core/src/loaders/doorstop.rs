//! Unity Doorstop, which starts BepInEx and Unity Mod Manager: finding which build a profile
//! has, its arguments, and the warning for a proxy built for the other architecture.

use super::{is_64_bit, Injection, RuntimePaths, Started, DOORSTOP_PROXIES};
use crate::{CoreError, Result, Session};
use umm_deploy::PlannedFile;
use umm_gamedef::{
    loader_name, DoorstopLoader, DoorstopTarget, GameDef, RelPath, BEPINEX_KIND, CORECLR_PATH,
    CORLIB_DIR, DOORSTOP3_ENABLED_FLAG, DOORSTOP3_TARGET_FLAG, DOORSTOP_CORECLR_FLAG,
    DOORSTOP_CORLIB_FLAG, DOORSTOP_ENABLED_FLAG, DOORSTOP_TARGET_FLAG,
};

/// The build a profile has and the Doorstop that starts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Doorstop {
    pub build: DoorstopTarget,
    /// 3 or 4: the two spell their arguments differently.
    pub major: u8,
    /// The proxy the pack ships, of [`DOORSTOP_PROXIES`].
    pub proxy: Option<&'static str>,
}

impl Started for Doorstop {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        let (enabled, target_flag) = if self.major == 3 {
            (DOORSTOP3_ENABLED_FLAG, DOORSTOP3_TARGET_FLAG)
        } else {
            (DOORSTOP_ENABLED_FLAG, DOORSTOP_TARGET_FLAG)
        };
        let mut args = vec![
            enabled.to_string(),
            "true".to_string(),
            target_flag.to_string(),
            rt.path(self.build.target()),
        ];
        if self.build == DoorstopTarget::V6Il2cpp {
            // The pack's .NET runtime lives in the runtime folder, not the game folder.
            args.extend([
                DOORSTOP_CORECLR_FLAG.to_string(),
                rt.path(CORECLR_PATH),
                DOORSTOP_CORLIB_FLAG.to_string(),
                rt.path(CORLIB_DIR),
            ]);
        }
        Ok(args)
    }

    fn proxy(&self) -> Option<&'static str> {
        self.proxy
    }
}

/// Finds which build the profile carries (by the assembly Doorstop would load) and its
/// Doorstop version. Errors when there is none, or when the pack cannot work.
pub(super) fn prepare(
    def: &GameDef,
    files: &[PlannedFile],
    ds: &DoorstopLoader,
) -> Result<Injection> {
    Ok(Box::new(check(def, files, ds)?))
}

pub(crate) fn check(def: &GameDef, files: &[PlannedFile], ds: &DoorstopLoader) -> Result<Doorstop> {
    let find = |p: &str| {
        files
            .iter()
            .find(|f| f.target.as_str().eq_ignore_ascii_case(p))
    };
    let Some(build) = ds
        .builds
        .iter()
        .copied()
        .find(|b| find(b.target()).is_some())
    else {
        let own = def.loader.as_ref().map_or(BEPINEX_KIND, |l| l.own_pack());
        let how = if def.ts_loader().is_some() {
            format!(
                "install the {} from the Thunderstore tab (it also comes with any mod that needs \
                 it), or import your own as the mod \"{own}\"",
                ds.name
            )
        } else {
            format!("import a {} as the mod \"{own}\"", ds.name)
        };
        return Err(CoreError::Invalid(format!(
            "the profile has no {}; {how}",
            ds.name
        )));
    };
    if build == DoorstopTarget::V6Il2cpp && find(CORECLR_PATH).is_none() {
        return Err(CoreError::Invalid(format!(
            "the {} pack has no {CORECLR_PATH}; reinstall the pack",
            build.label()
        )));
    }
    let read = |p: &str| {
        find(p)
            .and_then(|f| std::fs::read(&f.source).ok())
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    let major = match read(".doorstop_version")
        .and_then(|v| v.trim().chars().next().and_then(|c| c.to_digit(10)))
    {
        Some(m) => m as u8,
        // Doorstop 3 configs have an [UnityDoorstop] section; Doorstop 4 ones [General].
        None => match read("doorstop_config.ini") {
            Some(ini) if ini.contains("[UnityDoorstop]") => 3,
            _ => 4,
        },
    };
    if build == DoorstopTarget::V6Il2cpp && major < 4 {
        return Err(CoreError::Invalid(
            "this BepInEx 6 IL2CPP pack ships Doorstop 3, which cannot start IL2CPP games; use a newer pack".into(),
        ));
    }
    Ok(Doorstop {
        build,
        major,
        proxy: super::root_proxy(files, DOORSTOP_PROXIES),
    })
}

/// BepInEx packs known to suit a build of Unity game, by (64-bit, IL2CPP). Only 64-bit packs
/// are known; for a 32-bit game nothing is suggested.
pub(crate) fn known_bepinex_pack(game_64: bool, il2cpp: bool) -> Option<&'static str> {
    match (game_64, il2cpp) {
        (true, true) => Some("BepInEx-BepInExPack_IL2CPP"),
        (true, false) => Some("BepInEx-BepInExPack"),
        (false, _) => None,
    }
}

/// An installed BepInEx pack that cannot load in the game.
#[derive(Debug, Clone)]
pub struct LoaderMismatch {
    pub message: String,
    /// A known pack for the game's build (`Owner-Name`) to offer in its place.
    pub suggestion: Option<String>,
}

impl Session {
    /// A message when an installed mod loader pack (one recorded as a loader) ships a
    /// Doorstop proxy for the other architecture than the game's exe; `None` when it matches
    /// or cannot be told.
    pub(crate) fn loader_architecture_warning(&self, id: &str) -> Option<String> {
        self.loader_mismatch(id).map(|m| m.message)
    }

    pub(crate) fn loader_mismatch(&self, id: &str) -> Option<LoaderMismatch> {
        let def = self.def(id).ok()?.def;
        let exe = RelPath::parse(&def.launch.as_ref()?.exe).ok()?;
        let (root, _) = self.install_path(&def).ok()??;
        let game_64 = is_64_bit(&exe.to_path(&root))?;
        let il2cpp = root.join("GameAssembly.dll").is_file();
        let game = self.data.game(id);
        // Only packs some profile uses: a replaced pack, turned off, is not a problem.
        let in_use: Vec<String> = umm_store::list_profiles(&game)
            .iter()
            .filter_map(|n| umm_store::load_profile(&game, n).ok())
            .flat_map(|p| p.mods.into_iter().filter(|e| e.enabled).map(|e| e.id))
            .collect();
        for m in umm_store::list_mods(&game).ok()? {
            if !m.thunderstore.as_ref().is_some_and(|t| t.loader) || !in_use.contains(&m.id) {
                continue;
            }
            for file in m.files.keys() {
                if !DOORSTOP_PROXIES
                    .iter()
                    .any(|p| file.eq_ignore_ascii_case(p))
                {
                    continue;
                }
                let path = RelPath::parse(file)
                    .ok()?
                    .to_path(&game.mod_files_dir(&m.id));
                if is_64_bit(&path).is_some_and(|p| p != game_64) {
                    let bits = |b: bool| if b { "64-bit" } else { "32-bit" };
                    let current = m.thunderstore.as_ref().map(|t| t.full_name.as_str());
                    let kind = def
                        .loader
                        .as_ref()
                        .map_or(BEPINEX_KIND, |l| l.kind.as_str());
                    let (name, what) = if kind == BEPINEX_KIND {
                        ("BepInEx", "BepInEx pack")
                    } else {
                        (loader_name(kind), "package")
                    };
                    return Some(LoaderMismatch {
                        message: format!(
                            "{} is {}, but {} is {}, so {name} will not load. You can try installing an unlisted {what} built for {}.",
                            m.name,
                            bits(!game_64),
                            def.name,
                            bits(game_64),
                            bits(game_64)
                        ),
                        suggestion: known_bepinex_pack(game_64, il2cpp)
                            .filter(|_| kind == BEPINEX_KIND)
                            .filter(|s| current.is_none_or(|c| !c.eq_ignore_ascii_case(s)))
                            .map(str::to_string),
                    });
                }
            }
        }
        None
    }
}
