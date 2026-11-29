//! Northstar: given its profile folder as a launch argument.

use super::{has, missing, Injection, LoaderIntegration, RuntimePaths, Started};
use crate::{CoreError, Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::loaders::northstar::Northstar;
use umm_gamedef::{
    CompiledDef, LoaderKind, NORTHSTAR_DIR, NORTHSTAR_DLL, NORTHSTAR_FLAG, NORTHSTAR_PROFILE_FLAG,
    NORTHSTAR_PROXY,
};

impl LoaderIntegration for Northstar {
    fn prepare(
        &self,
        _s: &Session,
        _def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        if !has(&plan.files, NORTHSTAR_PROXY) || !has(&plan.files, NORTHSTAR_DLL) {
            return Err(missing(self.name()));
        }
        Ok(Box::new(Northstar))
    }
}

impl Started for Northstar {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        // Northstar reads its profile up to the first space, unless quoted in a way Windows
        // argument quoting does not produce.
        let dir = rt.path(NORTHSTAR_DIR);
        if dir.contains([' ', '"']) {
            return Err(CoreError::Invalid(format!(
                "Northstar cannot use a profile folder whose path has a space in it ({dir}); move UMM's data folder"
            )));
        }
        Ok(vec![
            NORTHSTAR_FLAG.to_string(),
            format!("{NORTHSTAR_PROFILE_FLAG}{dir}"),
        ])
    }
}
