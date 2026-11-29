//! Lovely: its proxy at the game folder's root, given its mod folder as a launch argument.

use super::{missing, Injection, LoaderIntegration, RuntimePaths, Started};
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::Plan;
use umm_gamedef::loaders::lovely::Lovely;
use umm_gamedef::RelPath;
use umm_gamedef::{CompiledDef, LoaderKind, LOVELY_DIR, LOVELY_MOD_DIR_FLAG, LOVELY_PROXIES};
use umm_store::Placement;

impl LoaderIntegration for Lovely {
    /// Errors when the profile has no Lovely (its proxy DLL at the game folder's root).
    fn prepare(
        &self,
        _s: &Session,
        _def: &CompiledDef,
        plan: &mut Plan,
        _root: &Path,
    ) -> Result<Injection> {
        let found = plan.files.iter().any(|f| {
            f.target.depth() == 1
                && LOVELY_PROXIES
                    .iter()
                    .any(|p| f.target.as_str().eq_ignore_ascii_case(p))
        });
        if !found {
            return Err(missing(self.name()));
        }
        Ok(Box::new(Lovely))
    }

    fn mod_root(&self, rels: &[RelPath]) -> Option<Option<Placement>> {
        Some(root(rels))
    }
}

impl Started for Lovely {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        Ok(vec![LOVELY_MOD_DIR_FLAG.to_string(), rt.path(LOVELY_DIR)])
    }

    fn proxied(&self) -> bool {
        true
    }

    fn proton_dll(&self) -> Option<&'static str> {
        Some("version")
    }
}

/// A Lovely mod's folder (Balatro's, with Steamodded): the shallowest one holding its
/// `lovely.toml`, its `lovely/` patches, its Steamodded manifest (`.json`) or a `.lua` file.
/// Lovely reads a mod's patches only from directly inside its folder in `mods/`, so wrapper
/// folders must go. The install rules give it a folder of its own there.
fn root(rels: &[RelPath]) -> Option<Placement> {
    let mut roots: Vec<(usize, String)> = rels
        .iter()
        .filter_map(|r| {
            let comps: Vec<&str> = r.components().collect();
            let name = comps.last()?.to_ascii_lowercase();
            // `<root>/lovely/<patch>.toml`
            if name.ends_with(".toml") {
                if let Some(i) = comps[..comps.len() - 1]
                    .iter()
                    .position(|c| c.eq_ignore_ascii_case("lovely"))
                {
                    return Some(comps[..i].to_vec());
                }
            }
            (name == "lovely.toml" || name.ends_with(".lua") || name.ends_with(".json"))
                .then(|| comps[..comps.len() - 1].to_vec())
        })
        .map(|c| (c.len(), c.join("/")))
        .collect();
    roots.sort();
    roots.dedup_by(|a, b| a.1.eq_ignore_ascii_case(&b.1));
    let (depth, root) = roots.first()?.clone();
    let guessed = roots.get(1).is_some_and(|(d, _)| *d == depth);
    let p = Placement {
        root,
        guessed,
        ..Default::default()
    };
    (p != Placement::default()).then_some(p)
}
