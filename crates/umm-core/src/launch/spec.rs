//! What to run and how to track it: the game's command, from its definition, its profile
//! and its mod loader.

use super::*;

/// A path as the game's loader expects it: backslashes only on Windows, so a data folder
/// given with `/` does not produce a mixed-separator argument.
pub(crate) fn native_path(p: &Path) -> String {
    let s = p.display().to_string();
    if cfg!(windows) {
        s.replace('/', "\\")
    } else {
        s
    }
}

/// Pure: turns a game definition and profile into what to run and how to track it.
#[cfg(test)]
pub(crate) fn build_spec(
    def: &GameDef,
    game_root: &Path,
    runtime_dir: &Path,
    profile: &Profile,
    injection: Option<&dyn Started>,
    steam_exe: Option<PathBuf>,
) -> Result<LaunchSpec> {
    build_spec_on(
        def,
        game_root,
        runtime_dir,
        profile,
        injection,
        steam_exe.map(SteamCmd::from),
        false,
    )
}

/// [`build_spec`] with Steam's command, for a game run through Proton (`proton`) or not.
/// Under Proton every game starts through Steam, which picks its Proton, and paths given to
/// it are Wine's.
pub(crate) fn build_spec_on(
    def: &GameDef,
    game_root: &Path,
    runtime_dir: &Path,
    profile: &Profile,
    injection: Option<&dyn Started>,
    steam: Option<SteamCmd>,
    proton: bool,
) -> Result<LaunchSpec> {
    let launch = def
        .launch
        .as_ref()
        .ok_or_else(|| CoreError::NoLaunch(def.id.clone()))?;
    let exe_rel = RelPath::parse(&launch.exe).map_err(|e| CoreError::Invalid(e.to_string()))?;

    // A loader that is a program of the system's (me3) starts the game itself, under Proton
    // too, given its own arguments and then the game's.
    if let Some((i, program)) = injection.and_then(|i| i.external().map(|p| (i, p))) {
        let mut args = i.args(&RuntimePaths {
            dir: runtime_dir,
            proton: false,
        })?;
        let game_args: Vec<String> = launch
            .args
            .iter()
            .chain(&profile.launch_args)
            .cloned()
            .collect();
        if !game_args.is_empty() {
            args.push("--".into());
            args.extend(game_args);
        }
        return Ok(LaunchSpec {
            program,
            args,
            env: Vec::new(),
            cwd: None,
            tracking: Tracking::names(def.process_names()),
        });
    }

    let mut game_args = launch.args.clone();
    if let Some(i) = injection {
        game_args.extend(i.args(&RuntimePaths {
            dir: runtime_dir,
            proton,
        })?);
    }
    game_args.extend(profile.launch_args.iter().cloned());

    // A loader with an exe of its own (SMAPI) starts the game with it loaded, in place of the
    // game's exe. Steam cannot start it, so not under Proton.
    if let Some(exe) = injection.and_then(|i| i.program()).filter(|_| !proton) {
        let mut names = def.process_names();
        names.extend(exe.file_name().map(str::to_string));
        return Ok(LaunchSpec {
            program: exe.to_path(game_root),
            args: game_args,
            env: Vec::new(),
            cwd: Some(game_root.to_path_buf()),
            tracking: Tracking::names(names),
        });
    }

    // A script extender's loader starts the game itself, with the extender loaded; a Steam
    // game started so still talks to the Steam client (overlay, playtime, achievements).
    // The loader exits once the game is up: the game is followed by its process names.
    if let Some(loader) = extender_loader(def, game_root).filter(|_| !proton) {
        let path = loader.to_path(game_root);
        // The loader too: one that fails (a game version it does not support) shows its error
        // and exits before the game starts, which ends the session instead of waiting.
        let mut names = def.process_names();
        if let Some(n) = loader.file_name() {
            names.push(n.to_string());
        }
        return Ok(LaunchSpec {
            cwd: path.parent().map(Path::to_path_buf),
            program: path,
            args: game_args,
            env: Vec::new(),
            tracking: Tracking::names(names),
        });
    }

    if launch.steam_relaunch == SteamRelaunch::ViaSteam || proton {
        let app_id = def.detect.steam_app_id.ok_or_else(|| {
            CoreError::Invalid("steam_relaunch = \"via_steam\" needs steam_app_id".into())
        })?;
        let steam = steam.ok_or_else(|| CoreError::Invalid("Steam was not found".into()))?;
        let mut args = steam.args;
        args.extend(["-applaunch".to_string(), app_id.to_string()]);
        args.extend(game_args);
        return Ok(LaunchSpec {
            program: steam.program,
            args,
            env: Vec::new(),
            cwd: None,
            tracking: Tracking::names(with_launchers(def, game_root)),
        });
    }
    Ok(LaunchSpec {
        program: exe_rel.to_path(game_root),
        args: game_args,
        env: Vec::new(),
        cwd: Some(game_root.to_path_buf()),
        tracking: Tracking::Job,
    })
}
