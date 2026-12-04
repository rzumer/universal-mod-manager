//! Rivet: its proxy and ini next to the game's exe, given its loader, mod folder and log as
//! launch arguments.

use super::{has, missing, place_by_exe, Injection, LoaderIntegration, RuntimePaths, Started};
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::loaders::rivet::Rivet;
use umm_gamedef::{
    CompiledDef, LoaderKind, RIVET_FLAGS, RIVET_LOADER, RIVET_LOG, RIVET_MODS_DIR, RIVET_PROXY,
};

impl LoaderIntegration for Rivet {
    fn prepare(
        &self,
        _s: &Session,
        def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        if !has(&plan.files, RIVET_PROXY) || !has(&plan.files, RIVET_LOADER) {
            return Err(missing(self.name()));
        }
        // Its proxy, and the ini it reads beside it, go next to the game's exe (Scrap
        // Mechanic's is in `Release/`), as r2modman puts the proxy.
        place_by_exe(&def.def, &mut plan.files, &[RIVET_PROXY, "Rivet.ini"]);
        Ok(Box::new(Rivet))
    }
}

impl Started for Rivet {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        let [enable, target, directory, log] = RIVET_FLAGS;
        Ok(vec![
            enable.to_string(),
            "true".to_string(),
            target.to_string(),
            rt.path(RIVET_LOADER),
            directory.to_string(),
            rt.path(RIVET_MODS_DIR),
            // Its log in the runtime folder, not left in the game folder.
            log.to_string(),
            rt.path(RIVET_LOG),
        ])
    }

    fn proxy(&self) -> Option<&'static str> {
        Some(RIVET_PROXY)
    }
}
