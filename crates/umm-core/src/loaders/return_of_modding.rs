//! Return of Modding: its proxy next to the game's exe, given the folder holding its own as a
//! launch argument.

use super::{missing, place_by_exe, Injection, LoaderIntegration, RuntimePaths, Started};
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::loaders::return_of_modding::ReturnOfModding;
use umm_gamedef::{CompiledDef, LoaderKind, ROM_PROXIES, ROM_ROOT_FLAG};

impl LoaderIntegration for ReturnOfModding {
    /// Puts its proxy DLL next to the game's exe (Hades II keeps its own in `Ship/`); errors
    /// when the profile has none.
    fn prepare(
        &self,
        _s: &Session,
        def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        if !place_by_exe(&def.def, &mut plan.files, ROM_PROXIES) {
            return Err(missing(self.name()));
        }
        Ok(Box::new(ReturnOfModding))
    }
}

impl Started for ReturnOfModding {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        // The loader adds `ReturnOfModding/` to the folder it is given.
        Ok(vec![ROM_ROOT_FLAG.to_string(), rt.root()])
    }

    fn proxied(&self) -> bool {
        true
    }
}
