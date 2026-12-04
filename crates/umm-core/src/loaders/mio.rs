//! The MIO Mod Loader: its proxy and folder in the game folder, given its mod and settings
//! folders as launch arguments.

use super::{has, missing, Injection, LoaderIntegration, RuntimePaths, Started};
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::loaders::mio::Mio;
use umm_gamedef::{
    CompiledDef, LoaderKind, MIO_CONFIG_DIR, MIO_CONFIG_FLAG, MIO_LOADER, MIO_MODS_DIR,
    MIO_MODS_FLAG, MIO_PROXY,
};

impl LoaderIntegration for Mio {
    fn prepare(
        &self,
        _s: &Session,
        _def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        if !has(&plan.files, MIO_PROXY) || !has(&plan.files, MIO_LOADER) {
            return Err(missing(self.name()));
        }
        Ok(Box::new(Mio))
    }
}

impl Started for Mio {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        Ok(vec![
            MIO_MODS_FLAG.to_string(),
            rt.path(MIO_MODS_DIR),
            MIO_CONFIG_FLAG.to_string(),
            rt.path(MIO_CONFIG_DIR),
        ])
    }

    fn proxy(&self) -> Option<&'static str> {
        Some(MIO_PROXY)
    }
}
