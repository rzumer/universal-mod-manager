//! Unreal games without a mod loader, for what their install rules cannot say alone: where
//! UE4SS's mods go depends on the UE4SS deployed, and each needs an `enabled.txt` to load.
//! The rules ([`umm_gamedef::setup::unreal_rules`]) put UE4SS mods in UE4SS 3's mod folder.

use crate::{Result, Session};
use std::collections::BTreeSet;
use std::path::Path;
use umm_deploy::{Plan, PlannedFile};
use umm_gamedef::setup::UE4SS_MODS;
use umm_gamedef::{CompiledDef, RelPath};
use umm_store::fsutil::{hash_file, write_atomic, IoCtx};

const UE4SS_DLL: &str = "ue4ss.dll";
const ENABLED: &str = "enabled.txt";
/// UMM's `enabled.txt` files, in the game's generated folder.
const GENERATED: &str = "ue4ss";

/// The exe folder (`<Project>/Binaries/Win64`) of a file in UE4SS 3's mod folder there.
fn bin_of(target: &RelPath) -> Option<&str> {
    let lower = target.as_str().to_lowercase();
    let at = lower.find(&format!("/{}/", UE4SS_MODS.to_lowercase()))?;
    target.as_str().get(..at)
}

/// Where the UE4SS for the exe folder `bin` reads its mods: UE4SS 3's folder, unless only an
/// older UE4SS (beside the exe) is there, in the plan or already in the game folder.
fn mods_dir(files: &[PlannedFile], root: &Path, bin: &str) -> String {
    let planned = |rel: &str| {
        let key = format!("{bin}/{rel}").to_lowercase();
        files.iter().any(|f| f.target.key() == key)
    };
    let on_disk = |rel: &str| umm_gamedef::kind::has_file_ci(root, &format!("{bin}/{rel}"));
    let new = format!("ue4ss/{UE4SS_DLL}");
    let old_only = !(planned(&new) || on_disk(&new)) && (planned(UE4SS_DLL) || on_disk(UE4SS_DLL));
    if old_only {
        format!("{bin}/Mods")
    } else {
        format!("{bin}/{UE4SS_MODS}")
    }
}

impl Session {
    /// Moves UE4SS mods to the folder the deployed UE4SS reads, and turns on each mod's folder
    /// with an `enabled.txt` where it has none. UE4SS (2.0 and later) starts the mods its
    /// `mods.txt` turns on, then every mod folder with an `enabled.txt`, whatever `mods.txt`
    /// says; a mod is a folder with `Scripts/` (Lua) or `dlls/` (C++) in it. The mods UE4SS
    /// comes with are left to its `mods.txt`.
    pub(crate) fn plan_ue4ss(&self, def: &CompiledDef, plan: &mut Plan, root: &Path) -> Result<()> {
        let bins: BTreeSet<String> = plan
            .files
            .iter()
            .filter_map(|f| bin_of(&f.target).map(str::to_string))
            .collect();
        if bins.is_empty() {
            return Ok(());
        }
        // The mods that bring UE4SS itself.
        let ue4ss_owners: BTreeSet<String> = plan
            .files
            .iter()
            .filter(|f| {
                f.target
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case(UE4SS_DLL))
            })
            .map(|f| f.owner.clone())
            .collect();
        let out = self.data.game(&def.def.id).generated_dir().join(GENERATED);
        if out.exists() {
            std::fs::remove_dir_all(&out).ctx(|| format!("removing {}", out.display()))?;
        }
        let mut added = Vec::new();
        for bin in bins {
            let from = format!("{bin}/{UE4SS_MODS}/").to_lowercase();
            let to = mods_dir(&plan.files, root, &bin);
            // Each mod folder there: its target, whose it is, whether it has an enabled.txt,
            // and whether it is a mod UE4SS starts (a `Scripts` or `dlls` folder in it).
            let mut folders: Vec<(String, String, bool, bool)> = Vec::new();
            for f in plan.files.iter_mut() {
                if !f.target.key().starts_with(&from) {
                    continue;
                }
                let Some(rest) = f.target.as_str().get(from.len()..).map(str::to_string) else {
                    continue;
                };
                f.target = RelPath::parse(&format!("{to}/{rest}"))?;
                let Some((folder, inside)) = rest.split_once('/') else {
                    continue;
                };
                let folder = format!("{to}/{folder}");
                let enabled = inside.eq_ignore_ascii_case(ENABLED);
                let top = inside.split('/').next().unwrap_or_default();
                let code = inside.contains('/')
                    && (top.eq_ignore_ascii_case("Scripts") || top.eq_ignore_ascii_case("dlls"));
                match folders
                    .iter_mut()
                    .find(|(d, ..)| d.eq_ignore_ascii_case(&folder))
                {
                    Some(entry) => {
                        entry.2 |= enabled;
                        entry.3 |= code;
                    }
                    None => folders.push((folder, f.owner.clone(), enabled, code)),
                }
            }
            for (folder, owner, enabled, code) in folders {
                if enabled || !code || ue4ss_owners.contains(&owner) {
                    continue;
                }
                let name = folder.rsplit('/').next().unwrap_or(&folder);
                let src = out.join(&owner).join(name).join(ENABLED);
                write_atomic(&src, b"").ctx(|| format!("writing {}", src.display()))?;
                added.push(PlannedFile {
                    target: RelPath::parse(&format!("{folder}/{ENABLED}"))?,
                    hash: hash_file(&src).ctx(|| format!("hashing {}", src.display()))?,
                    size: 0,
                    source: src,
                    owner,
                    writable: false,
                });
            }
        }
        plan.files.extend(added);
        plan.files.sort_by_key(|f| f.target.key());
        Ok(())
    }
}

/// Whether a plan has two loaders that both read `LogicMods/` (UE4SS's and Interpose), with
/// mods there for them: each may load those mods.
pub(crate) fn logic_mods_twice(files: &[PlannedFile]) -> bool {
    let has = |pred: &dyn Fn(&str) -> bool| files.iter().any(|f| pred(&f.target.key()));
    has(&|k| k.ends_with("/ue4ss.dll") || k == UE4SS_DLL)
        && has(&|k| k.ends_with("/interpose_p.pak"))
        && has(&|k| k.contains("/content/paks/logicmods/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exe_folder_is_found_from_a_ue4ss_mod_file() {
        let t = RelPath::parse("Game/Binaries/Win64/ue4ss/Mods/x/Scripts/main.lua").unwrap();
        assert_eq!(bin_of(&t), Some("Game/Binaries/Win64"));
        let t = RelPath::parse("Game/Content/Paks/~mods/a.pak").unwrap();
        assert_eq!(bin_of(&t), None);
    }
}
