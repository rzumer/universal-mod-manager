//! BepisLoader: its hook in the game folder, given each process's BepInEx as launch
//! arguments.

use super::{has, missing, Injection, LoaderIntegration, RuntimePaths, Started};
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::loaders::bepisloader::BepisLoader;
use umm_gamedef::{
    CompiledDef, LoaderKind, BEPISLOADER_ENABLE_FLAG, BEPISLOADER_HOOK,
    BEPISLOADER_RENDERER_PRELOADERS, BEPISLOADER_TARGET_FLAG, DOORSTOP_ENABLED_FLAG,
    DOORSTOP_TARGET_FLAG,
};

/// BepisLoader as a profile has it: the renderer's BepInEx preloader, when it has that.
pub(crate) struct BepisLoaderStart {
    pub renderer: Option<&'static str>,
}

impl LoaderIntegration for BepisLoader {
    fn prepare(
        &self,
        _s: &Session,
        _def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        if !has(&plan.files, BEPISLOADER_HOOK) {
            return Err(missing(self.name()));
        }
        // The renderer's BepInEx is a package of its own; without it, only the main process
        // is modded.
        let renderer = BEPISLOADER_RENDERER_PRELOADERS
            .iter()
            .copied()
            .find(|p| has(&plan.files, p));
        Ok(Box::new(BepisLoaderStart { renderer }))
    }
}

impl Started for BepisLoaderStart {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        let mut args = vec![
            BEPISLOADER_ENABLE_FLAG.to_string(),
            BEPISLOADER_TARGET_FLAG.to_string(),
            rt.path("BepInEx"),
        ];
        // The renderer, a Unity process the game starts, gets Doorstop's arguments.
        if let Some(preloader) = self.renderer {
            args.extend([
                DOORSTOP_ENABLED_FLAG.to_string(),
                "true".to_string(),
                DOORSTOP_TARGET_FLAG.to_string(),
                rt.path(preloader),
            ]);
        }
        Ok(args)
    }

    fn proxy(&self) -> Option<&'static str> {
        Some(BEPISLOADER_HOOK)
    }

    /// Wine has no `hostfxr` of its own to prefer; the renderer's Doorstop proxy is the one
    /// it would pass over.
    fn proton_dll(&self) -> Option<&'static str> {
        Some("winhttp")
    }
}
