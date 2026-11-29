//! Unity Mod Manager, started by Unity Doorstop (see [`super::doorstop`]).

use super::{Injection, LoaderIntegration};
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::loaders::unity_mod_manager::UnityModManager;
use umm_gamedef::{CompiledDef, LoaderKind};

impl LoaderIntegration for UnityModManager {
    fn prepare(
        &self,
        _s: &Session,
        def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        let ds = self
            .doorstop()
            .expect("Unity Mod Manager is started by Doorstop");
        super::doorstop::prepare(&def.def, &plan.files, &ds)
    }
}
