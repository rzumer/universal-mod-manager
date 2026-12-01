//! me3: found where its installer puts it (or on the `PATH`, or the copy UMM downloaded on
//! Windows when asked: its portable build), and started in place of the
//! game with the profile UMM writes in the runtime folder, which names the profile's loose
//! files and DLLs there. It starts the game itself (through Proton on Linux, which it finds in
//! Steam), so it runs the same way on both systems.

use super::{Injection, LoaderIntegration, RuntimePaths, Started};
use crate::launch::native_path;
use crate::tools::{Asset, Pinned};
use crate::{CoreError, Result, Session};
use std::path::{Path, PathBuf};
use umm_deploy::Plan;
use umm_gamedef::loaders::me3::Me3;
use umm_gamedef::{me3_game, CompiledDef, RelPath, ME3_NATIVES_DIR, ME3_PACKAGE_DIR, ME3_PROFILE};
use umm_store::fsutil::{write_atomic, IoCtx};
use walkdir::WalkDir;

/// me3 as a deploy found it.
pub(crate) struct Me3Start {
    /// me3's own program.
    pub program: PathBuf,
    /// The game's id for me3.
    pub game: &'static str,
    /// The game's exe, in the folder UMM knows (not necessarily Steam's).
    pub exe: PathBuf,
}

/// The release UMM downloads when asked: the portable build, on Windows only (on Linux its
/// installer also sets up the Windows parts me3 runs through Proton).
pub(crate) const ME3: Pinned = Pinned {
    id: "me3",
    name: "me3",
    repo: "garyttierney/me3",
    release: "v0.13.0",
    version: "0.13.0",
    licence: "Apache-2.0 or MIT",
    asset: if cfg!(windows) {
        Some(Asset {
            file: "me3-windows-amd64.zip",
            sha256: "a8b693c574106f20532ab1e8b58b2452f37370679b938a884fe75f87f9b68c2b",
            size: 7_402_971,
        })
    } else {
        None
    },
    exe: "me3.exe",
};

/// Where me3 is: `UMM_ME3` when set (a copy kept elsewhere); else on the `PATH`, where its
/// installer adds it; else where its installer puts it; else the copy UMM downloaded.
pub(crate) fn find_me3(data_root: &Path) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("UMM_ME3") {
        let p = PathBuf::from(p);
        return p.is_file().then_some(p);
    }
    let name = if cfg!(windows) { "me3.exe" } else { "me3" };
    let on_path = std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join(name))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let installed = if cfg!(windows) {
        dirs::data_local_dir().map(|d| d.join("Programs/garyttierney/me3/bin/me3.exe"))
    } else {
        dirs::home_dir().map(|h| h.join(".local/bin/me3"))
    };
    on_path
        .into_iter()
        .chain(installed)
        .find(|p| p.is_file())
        .or_else(|| ME3.installed(data_root))
}

/// Why a launch cannot go ahead without me3, and how to get it.
pub(crate) fn me3_missing() -> String {
    if ME3.asset.is_some() {
        "me3 is not installed: download it from the Health tab, or install it from \
         github.com/garyttierney/me3/releases"
            .into()
    } else {
        "me3 is not installed: install it from github.com/garyttierney/me3/releases \
         (installer.sh)"
            .into()
    }
}

impl LoaderIntegration for Me3 {
    /// Errors when me3 is not installed, or does not support the game.
    fn prepare(
        &self,
        s: &Session,
        def: &CompiledDef,
        _plan: &mut Plan,
        root: &Path,
    ) -> Result<Injection> {
        let game = me3_game(&def.def).ok_or_else(|| {
            CoreError::Invalid(format!(
                "me3 does not support {}: it runs Elden Ring, Elden Ring Nightreign, Dark Souls III, Sekiro and Armored Core VI",
                def.def.name
            ))
        })?;
        let program = find_me3(s.data.root()).ok_or_else(|| CoreError::Invalid(me3_missing()))?;
        let exe = def
            .def
            .launch
            .as_ref()
            .and_then(|l| RelPath::parse(&l.exe).ok())
            .map(|e| e.to_path(root))
            .ok_or_else(|| CoreError::NoLaunch(def.def.id.clone()))?;
        Ok(Box::new(Me3Start {
            program,
            game: game.id,
            exe,
        }))
    }
}

impl Started for Me3Start {
    /// me3's own arguments; it is a program of the system's, given the system's paths, under
    /// Proton too.
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        Ok(vec![
            "launch".into(),
            "--game".into(),
            self.game.into(),
            "--profile".into(),
            native_path(&rt.dir.join(ME3_PROFILE)),
            "--exe".into(),
            native_path(&self.exe),
        ])
    }

    fn external(&self) -> Option<PathBuf> {
        Some(self.program.clone())
    }

    fn synced(&mut self, dir: &Path) -> Result<()> {
        let path = dir.join(ME3_PROFILE);
        write_atomic(&path, profile(dir, self.game).as_bytes())
            .ctx(|| format!("writing {}", path.display()))?;
        Ok(())
    }
}

/// The me3 profile for the runtime folder `dir`: its loose files as one package, and each DLL
/// among its natives, by path (relative paths are the profile's folder's). The DLLs of a Mod
/// Engine 2 that came with a mod are left out: me3 replaces it.
pub(crate) fn profile(dir: &Path, game: &str) -> String {
    let quote = |s: &str| toml::Value::String(s.to_string()).to_string();
    let mut out = format!(
        "# Written by UMM at each launch, for this profile's mods.\nprofileVersion = \"v1\"\n\n[[supports]]\ngame = {}\n",
        quote(game)
    );
    if dir.join(ME3_PACKAGE_DIR).is_dir() {
        out += &format!(
            "\n[[packages]]\nid = \"umm\"\npath = {}\n",
            quote(ME3_PACKAGE_DIR)
        );
    }
    let natives = dir.join(ME3_NATIVES_DIR);
    let dlls = WalkDir::new(&natives)
        .sort_by_file_name()
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let rel = RelPath::from_path(e.path().strip_prefix(dir).ok()?).ok()?;
            let dll = rel
                .file_name()
                .is_some_and(|n| n.to_ascii_lowercase().ends_with(".dll"));
            let mod_engine_2 = rel.components().any(|c| {
                c.eq_ignore_ascii_case("modengine2") || c.eq_ignore_ascii_case("modengine2.dll")
            });
            (dll && !mod_engine_2).then(|| String::from(rel))
        });
    for d in dlls {
        out += &format!("\n[[natives]]\npath = {}\n", quote(&d));
    }
    out
}
