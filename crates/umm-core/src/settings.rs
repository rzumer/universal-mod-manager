//! Mods' settings files that go in the game folder, for games without a mod loader's
//! per-profile folder: a mod's file the game definition marks writable (`**/*.ini`, `*.cfg`,
//! `*.json`) and that is not a manifest. Each profile keeps its own copy of each, made from
//! the mod's when first needed, in [`GameDir::settings_dir`]; that copy is what is placed, the
//! Configs tab edits it, and the game's own edits to it are saved back into it when mods are
//! restored (see `keep_edits` in the deploy journal), rather than set aside.

use crate::{Result, Session};
use std::fs;
use std::path::{Path, PathBuf};
use umm_deploy::{build_plan, Plan, PlannedFile};
use umm_gamedef::{CompiledDef, LoaderKind, RelPath};
use umm_store::fsutil::{clear_readonly, hash_file, IoCtx};
use umm_store::{GameDir, Profile};

/// Files that describe a mod to the game or a tool rather than hold its settings.
const MANIFESTS: &[&str] = &[
    "manifest.json",
    "info.json",
    "mod.json",
    "modinfo.json",
    "modinfo.ini",
    "package.json",
    "meta.ini",
    "submodule.xml",
];

/// A mod's settings file, for a profile.
#[derive(Debug, Clone)]
pub(crate) struct ModSetting {
    /// Where it goes.
    pub target: RelPath,
    /// The mod's own, in the store.
    pub source: PathBuf,
    /// The mod.
    pub owner: String,
}

/// Whether a planned file is a mod's settings file kept per profile: writable, from the mod
/// store (not a file UMM generates or a patch's result), not a manifest, and not going to the
/// mod loader's per-profile folder, which keeps its own.
fn is_mod_setting(f: &PlannedFile, mods_dir: &Path, rl: Option<&dyn LoaderKind>) -> bool {
    let name = f
        .target
        .file_name()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let in_runtime = rl.is_some_and(|rl| {
        f.target
            .first()
            .is_some_and(|c| rl.runtime_dirs().iter().any(|d| c.eq_ignore_ascii_case(d)))
    });
    f.writable
        && f.source.starts_with(mods_dir)
        && !MANIFESTS.contains(&name.as_str())
        && !in_runtime
}

/// Makes a profile's copy of a settings file from the mod's, when it has none yet.
fn seed(copy: &Path, source: &Path) -> Result<()> {
    if copy.is_file() {
        return Ok(());
    }
    if let Some(parent) = copy.parent() {
        fs::create_dir_all(parent).ctx(|| format!("creating {}", parent.display()))?;
    }
    fs::copy(source, copy).ctx(|| format!("copying {}", source.display()))?;
    clear_readonly(copy).ctx(|| format!("updating {}", copy.display()))?;
    Ok(())
}

impl Session {
    /// The settings files the profile's enabled mods put in the game folder.
    pub(crate) fn mod_settings(
        &self,
        def: &CompiledDef,
        game: &GameDir,
        profile: &Profile,
    ) -> Result<Vec<ModSetting>> {
        let root = self.install_path(&def.def)?.map(|(p, _)| p);
        let plan = build_plan(game, def, profile, root.as_deref())?;
        let rl = def.def.runtime_loader();
        let mods = game.mods_dir();
        Ok(plan
            .files
            .into_iter()
            .filter(|f| is_mod_setting(f, &mods, rl))
            .map(|f| ModSetting {
                target: f.target,
                source: f.source,
                owner: f.owner,
            })
            .collect())
    }

    /// The profile's copy of a mod's settings file, made from the mod's when it has none.
    pub(crate) fn profile_setting(
        &self,
        game: &GameDir,
        profile: &str,
        setting: &ModSetting,
    ) -> Result<PathBuf> {
        let copy = setting.target.to_path(&game.settings_dir(profile));
        seed(&copy, &setting.source)?;
        Ok(copy)
    }

    /// Places the profile's copies of its mods' settings files instead of the mods' own, and
    /// marks them so the game's edits are saved back into them. `plan` holds the files for
    /// the game folder only (the loader's per-profile folder already split off).
    pub(crate) fn use_profile_settings(
        &self,
        game: &GameDir,
        profile: &str,
        plan: &mut Plan,
    ) -> Result<()> {
        let dir = game.settings_dir(profile);
        let mods = game.mods_dir();
        for f in plan.files.iter_mut() {
            if !is_mod_setting(f, &mods, None) {
                continue;
            }
            let copy = f.target.to_path(&dir);
            seed(&copy, &f.source)?;
            f.size = fs::metadata(&copy)
                .ctx(|| format!("reading {}", copy.display()))?
                .len();
            f.hash = hash_file(&copy).ctx(|| format!("hashing {}", copy.display()))?;
            f.source = copy;
            plan.keep_edits.insert(f.target.key());
        }
        Ok(())
    }
}
