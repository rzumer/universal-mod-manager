//! GDWeave: its proxy at the game folder's root, given its folder as a launch argument.

use super::{has, missing, Injection, LoaderIntegration, RuntimePaths, Started};
use crate::{CoreError, Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::loaders::gdweave::GDWeave;
use umm_gamedef::{CompiledDef, LoaderKind, GDWEAVE_DIR, GDWEAVE_FOLDER_FLAG, GDWEAVE_PROXY};

impl LoaderIntegration for GDWeave {
    /// Errors when the profile has no GDWeave: its proxy DLL at the game folder's root, and
    /// its core in its folder.
    fn prepare(
        &self,
        _s: &Session,
        _def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        let core = format!("{}/core/", GDWEAVE_DIR.to_lowercase());
        let core = plan
            .files
            .iter()
            .any(|f| f.target.as_str().to_lowercase().starts_with(&core));
        if !has(&plan.files, GDWEAVE_PROXY) || !core {
            return Err(missing(self.name()));
        }
        Ok(Box::new(GDWeave))
    }
}

impl Started for GDWeave {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        // GDWeave keeps only what comes before a second `=`.
        let dir = rt.path(GDWEAVE_DIR);
        if dir.contains('=') {
            return Err(CoreError::Invalid(format!(
                "GDWeave cannot use a folder whose path has \"=\" in it ({dir}); move UMM's data folder"
            )));
        }
        Ok(vec![format!("{GDWEAVE_FOLDER_FLAG}{dir}")])
    }

    fn proxy(&self) -> Option<&'static str> {
        Some(GDWEAVE_PROXY)
    }
}
