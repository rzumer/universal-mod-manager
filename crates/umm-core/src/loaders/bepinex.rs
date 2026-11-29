//! BepInEx, started by Unity Doorstop (see [`super::doorstop`]).

use super::{Injection, LoaderIntegration};
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::loaders::bepinex::BepInEx;
use umm_gamedef::{CompiledDef, LoaderKind};

impl LoaderIntegration for BepInEx {
    fn prepare(
        &self,
        _s: &Session,
        def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        let ds = self.doorstop().expect("BepInEx is started by Doorstop");
        super::doorstop::prepare(&def.def, &plan.files, &ds)
    }
}
