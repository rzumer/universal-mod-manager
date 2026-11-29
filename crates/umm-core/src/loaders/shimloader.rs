//! Shimloader: UE4SS behind a proxy, next to an Unreal game's real exe, pointed at its folders
//! in the runtime folder.

use super::{missing, Injection, LoaderIntegration, RuntimePaths, Started};
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::{Plan, PlannedFile};
use umm_gamedef::loaders::shimloader::Shimloader;
use umm_gamedef::{CompiledDef, LoaderKind, RelPath, SHIMLOADER_DIRS};
use umm_store::fsutil::IoCtx;

/// Shimloader as a profile has it: the folder its UE4SS is in (the game's real exe's).
pub(crate) struct ShimloaderStart {
    pub bin: RelPath,
}

impl LoaderIntegration for Shimloader {
    fn prepare(
        &self,
        _s: &Session,
        _def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        Ok(Box::new(ShimloaderStart {
            bin: find(&plan.files).ok_or_else(|| missing(self.name()))?,
        }))
    }
}

/// The folder of Shimloader's UE4SS among the files for the game folder.
fn find(files: &[PlannedFile]) -> Option<RelPath> {
    files
        .iter()
        .filter(|f| {
            f.target
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("ue4ss.dll"))
        })
        .find_map(|f| f.target.parent())
}

impl Started for ShimloaderStart {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        Ok(SHIMLOADER_DIRS
            .iter()
            .flat_map(|(flag, rel)| [flag.to_string(), rt.path(rel)])
            .collect())
    }

    /// An Unreal game's real exe, next to Shimloader, looks for `steam_appid.txt` in its own
    /// folder: without it the game restarts through Steam, losing Shimloader's arguments.
    fn exe_dir(&self) -> Option<RelPath> {
        Some(self.bin.clone())
    }

    /// Shimloader wants every folder it is given to exist.
    fn synced(&mut self, dir: &Path) -> Result<()> {
        for (_, rel) in SHIMLOADER_DIRS {
            let p = RelPath::parse(rel).expect("valid path").to_path(dir);
            std::fs::create_dir_all(&p).ctx(|| format!("creating {}", p.display()))?;
        }
        Ok(())
    }
}
