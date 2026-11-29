//! The Godot Mod Loader: built into some games, set up for each session in the others, given
//! its mod folder as a launch argument (see [`crate::patching::godotml`] for its setup).

use super::{
    file_contains, game_exe, has, missing, Injection, LoaderIntegration, RuntimePaths, Started,
};
use crate::patching::godotml::is_loader_file;
use crate::{Result, Session};
use std::path::Path;
use umm_deploy::{Plan, PlannedFile};
use umm_gamedef::loaders::godotml::GodotML;
use umm_gamedef::{
    CompiledDef, GameDef, LoaderKind, GODOTML_AUTOLOAD, GODOTML_ENABLE_FLAG, GODOTML_MODS_DIR,
    GODOTML_MODS_FLAG,
};
use umm_store::GameDir;

/// The Godot Mod Loader as a profile has it. `in_game`: not built into the game, so its own
/// files go to the game folder for the session.
pub(crate) struct GodotMLStart {
    pub in_game: bool,
}

impl LoaderIntegration for GodotML {
    fn prepare(
        &self,
        s: &Session,
        def: &CompiledDef,
        plan: &mut Plan,
        root: &Path,
    ) -> Result<Injection> {
        let in_game = !godotml_built_in(&def.def, root);
        if in_game {
            // Set up for the session: the loader's files and what its setup makes go to the
            // game folder, journaled.
            let loader: Vec<PlannedFile> = plan
                .files
                .iter()
                .filter(|f| is_loader_file(f))
                .cloned()
                .collect();
            if !has(&loader, "addons/mod_loader/mod_loader_setup.gd") {
                return Err(missing(self.name()));
            }
            let made = s.godotml_setup_files(&def.def, root, &loader)?;
            plan.files
                .retain(|f| !made.iter().any(|m| m.target.key() == f.target.key()));
            plan.files.extend(made);
        }
        Ok(Box::new(GodotMLStart { in_game }))
    }
}

impl Started for GodotMLStart {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        Ok(vec![
            GODOTML_ENABLE_FLAG.to_string(),
            GODOTML_MODS_FLAG.to_string(),
            rt.path(GODOTML_MODS_DIR),
        ])
    }

    fn in_game(&self, file: &PlannedFile) -> bool {
        self.in_game && is_loader_file(file)
    }

    fn deployed(&self, s: &Session, game: &GameDir, root: &Path, profile: &str) {
        s.place_godotml_hooks(game, root, profile);
    }
}

/// Whether the game has the Godot Mod Loader built in: its project settings, in its pack
/// (`<exe>.pck`, or inside the exe), load it. Otherwise UMM sets it up for each session.
pub(crate) fn godotml_built_in(def: &GameDef, root: &Path) -> bool {
    let autoload = format!("*{GODOTML_AUTOLOAD}");
    let Some(exe) = game_exe(def, root) else {
        return false;
    };
    [exe.with_extension("pck"), exe]
        .iter()
        .any(|f| file_contains(f, autoload.as_bytes()))
}
