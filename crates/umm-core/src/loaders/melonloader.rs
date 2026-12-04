//! MelonLoader, given its base folder (the runtime folder) as a launch argument.

use super::{missing, Injection, LoaderIntegration, RuntimePaths, Started};
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::loaders::melonloader::MelonLoader;
use umm_gamedef::{
    CompiledDef, LoaderKind, RelPath, MELONLOADER_BASEDIR_FLAG, MELONLOADER_GENERATED,
    MELONLOADER_REGENERATE_FLAG,
};

/// MelonLoader as a profile has it. `regenerate`: the runtime folder has no generated game
/// assemblies yet.
pub(crate) struct MelonLoaderStart {
    pub regenerate: bool,
    /// The proxy it ships, of [`MELONLOADER_PROXIES`].
    pub proxy: Option<&'static str>,
}

/// The proxy DLLs MelonLoader ships one of, at the game folder's root.
const MELONLOADER_PROXIES: &[&str] = &["version.dll", "winmm.dll", "winhttp.dll"];

impl LoaderIntegration for MelonLoader {
    /// Errors when the profile has no MelonLoader (its `MelonLoader.dll`, under
    /// `MelonLoader/`).
    fn prepare(
        &self,
        _s: &Session,
        _def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        let found = plan.files.iter().any(|f| {
            f.target
                .first()
                .is_some_and(|c| c.eq_ignore_ascii_case("MelonLoader"))
                && f.target
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("MelonLoader.dll"))
        });
        if !found {
            return Err(missing(self.name()));
        }
        // Whether assemblies need generating is known once the folder is synced.
        Ok(Box::new(MelonLoaderStart {
            regenerate: false,
            proxy: super::root_proxy(&plan.files, MELONLOADER_PROXIES),
        }))
    }
}

impl Started for MelonLoaderStart {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        let mut args = vec![MELONLOADER_BASEDIR_FLAG.to_string(), rt.root()];
        if self.regenerate {
            args.push(MELONLOADER_REGENERATE_FLAG.to_string());
        }
        Ok(args)
    }

    fn proxy(&self) -> Option<&'static str> {
        self.proxy
    }

    fn synced(&mut self, dir: &Path) -> Result<()> {
        self.regenerate = !MELONLOADER_GENERATED.iter().any(|rel| {
            RelPath::parse(rel)
                .expect("valid path")
                .to_path(dir)
                .is_file()
        });
        Ok(())
    }
}
