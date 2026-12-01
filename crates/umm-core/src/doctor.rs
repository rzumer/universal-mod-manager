//! Health checks for a game: where it is installed, whether mods are still deployed, what was
//! left behind, and whether the stored mods are as they were imported. Each finding says what
//! fixes it, so the app can offer a button and the CLI the command.

use crate::{Result, Session};
use std::fs;
use std::path::PathBuf;
use umm_deploy::Journal;
use umm_gamedef::IN_GAME_BACKUP_DIR;
use umm_store::fsutil::{count_files, dir_is_empty};
use umm_store::{Verify, MOD_META_FILE};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Info,
    Warn,
    Error,
}

/// What fixes a finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    /// Putting the game folder back as it was: mods are still deployed.
    Revert,
    /// Choosing the game's folder.
    SetGameFolder,
    /// Looking through a folder (and deleting what is not needed).
    OpenFolder(PathBuf),
    /// Importing the loader mod the game definition names, under this id.
    ImportLoader(String),
    /// Undoing the Workshop subscription changes a session left (see
    /// [`crate::subscriptions`]): UMM's app does, signed in to Steam.
    RestoreSubscriptions,
    /// Getting a program the game needs: from its releases page, or downloaded by UMM where
    /// it has a build for this system.
    DownloadTool(crate::Tool),
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub level: Level,
    pub message: String,
    pub fix: Option<Fix>,
}

fn f(level: Level, message: impl Into<String>) -> Finding {
    Finding {
        level,
        message: message.into(),
        fix: None,
    }
}

fn fixed(level: Level, message: impl Into<String>, fix: Fix) -> Finding {
    Finding {
        fix: Some(fix),
        ..f(level, message)
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub(crate) fn run(s: &Session, id: &str, files: Verify) -> Result<Vec<Finding>> {
    let mut out = Vec::new();
    let def = s.def(id)?;
    let game = s.game_dir(id);

    let install = s.install_path(&def.def)?;
    // A folder set in game.toml that is gone: say which, rather than just "not found".
    let missing = def.def.detect.path.as_ref().filter(|p| !p.is_dir());
    match (&install, missing) {
        (Some((p, via)), None) if p.is_dir() => out.push(f(
            Level::Ok,
            format!("Installed at {} (via {via})", p.display()),
        )),
        (_, Some(p)) | (Some((p, _)), None) => out.push(fixed(
            Level::Warn,
            format!("Game folder missing (uninstalled?): {}", p.display()),
            Fix::SetGameFolder,
        )),
        (None, None) => out.push(fixed(
            Level::Warn,
            "Game folder not found",
            Fix::SetGameFolder,
        )),
    }

    // Workshop subscriptions a session changed and could not undo yet.
    let changes = s.pending_subscription_changes(id).unwrap_or_default();
    if !changes.is_empty() {
        let on = changes.iter().filter(|c| c.1).count();
        let parts = [
            (on > 0).then(|| format!("{on} subscribed")),
            (changes.len() > on).then(|| format!("{} unsubscribed", changes.len() - on)),
        ];
        let what: Vec<String> = parts.into_iter().flatten().collect();
        // While the game runs, its session is not over: they are restored when it exits.
        if s.is_running(&def.def).unwrap_or(false) {
            out.push(f(
                Level::Info,
                format!(
                    "Workshop subscriptions changed for this session ({}): restored when the game exits",
                    what.join(", ")
                ),
            ));
        } else {
            out.push(fixed(
                Level::Warn,
                format!(
                    "Workshop subscriptions from a session not restored: {}",
                    what.join(", ")
                ),
                Fix::RestoreSubscriptions,
            ));
        }
    }

    match Journal::load(&game.journal_path()) {
        Ok(Some(j)) => out.push(fixed(
            Level::Warn,
            format!("Mods deployed (profile `{}`)", j.profile),
            Fix::Revert,
        )),
        Ok(None) => {
            out.push(f(Level::Ok, "Nothing deployed"));
            if !dir_is_empty(&game.backups_dir()).unwrap_or(false) {
                out.push(fixed(
                    Level::Error,
                    format!(
                        "Stray backups, maybe original game files: {}",
                        game.backups_dir().display()
                    ),
                    Fix::OpenFolder(game.backups_dir()),
                ));
            }
            if let Some((root, _)) = &install {
                let b = root.join(IN_GAME_BACKUP_DIR);
                if b.exists() {
                    out.push(fixed(
                        Level::Error,
                        format!(
                            "Stray backups in the game folder, maybe original game files: {}",
                            b.display()
                        ),
                        Fix::OpenFolder(b),
                    ));
                }
            }
        }
        Err(e) => out.push(f(
            Level::Error,
            format!("Deployment record unreadable: {e}"),
        )),
    }

    if game.quarantine_dir().is_dir() {
        let n = count_files(&game.quarantine_dir());
        if n > 0 {
            out.push(fixed(
                Level::Info,
                format!(
                    "{} quarantined (changed while deployed): {}",
                    plural(n, "file", "files"),
                    game.quarantine_dir().display()
                ),
                Fix::OpenFolder(game.quarantine_dir()),
            ));
        }
    }
    if game.staging_dir().is_dir() && !dir_is_empty(&game.staging_dir()).unwrap_or(true) {
        out.push(fixed(
            Level::Info,
            format!(
                "Leftovers of an interrupted import, safe to delete: {}",
                game.staging_dir().display()
            ),
            Fix::OpenFolder(game.staging_dir()),
        ));
    }

    if let Ok(rd) = fs::read_dir(game.mods_dir()) {
        for e in rd.filter_map(|e| e.ok()) {
            if e.path().is_dir() && !e.path().join(MOD_META_FILE).exists() {
                out.push(fixed(
                    Level::Warn,
                    format!(
                        "Incomplete mod folder (no {MOD_META_FILE}): {}",
                        e.path().display()
                    ),
                    Fix::OpenFolder(e.path()),
                ));
            }
        }
    }
    let mods = umm_store::list_mods(&game)?;
    let mut clean = 0;
    for m in &mods {
        let issues = umm_store::verify_mod(&game, m, files)?;
        if issues.is_empty() {
            clean += 1;
            continue;
        }
        let shown: Vec<String> = issues.iter().take(5).map(|i| i.to_string()).collect();
        let more = issues.len().saturating_sub(5);
        out.push(f(
            Level::Warn,
            format!(
                "Mod `{}` changed since import: {}{}",
                m.id,
                shown.join(", "),
                if more > 0 {
                    format!(", +{more} more")
                } else {
                    String::new()
                }
            ),
        ));
    }
    out.push(summary(clean, mods.len(), files));

    // Workshop items are Steam's, not installed in UMM. One not subscribed to is subscribed to
    // while the profile is played, unless Steam no longer shows it (removed from the
    // Workshop, or made private).
    let subscribed = s.workshop_subscribed_ids(&def.def);
    let app = def.def.detect.steam_app_id;
    let gone = app.map(|a| s.workshop_gone(a)).unwrap_or_default();
    let titles = app.map(|a| s.workshop_titles(a)).unwrap_or_default();
    for name in umm_store::list_profiles(&game) {
        let p = umm_store::load_profile(&game, &name)?;
        for m in &p.mods {
            if let Some(item) = m.workshop_item() {
                let unsubscribed = subscribed.as_ref().is_some_and(|s| !s.contains(item));
                if unsubscribed && gone.contains(item) {
                    let what = match titles.get(item) {
                        Some(t) => format!("`{t}` (Workshop item {item})"),
                        None => format!("Workshop item {item}"),
                    };
                    out.push(f(
                        Level::Warn,
                        format!(
                            "Profile `{name}`: {what} is no longer on the Workshop, so it \
                             cannot be subscribed to while you play: remove it from the profile"
                        ),
                    ));
                }
            } else if !mods.iter().any(|x| x.id == m.id) {
                out.push(f(
                    Level::Warn,
                    format!("Profile `{name}`: `{}` not installed", m.id),
                ));
            }
        }
    }
    // An Unreal game with both UE4SS and Interpose on: each reads LogicMods.
    if def.def.loader.is_none() {
        let root = install.as_ref().map(|(p, _)| p.as_path());
        for name in umm_store::list_profiles(&game) {
            let p = umm_store::load_profile(&game, &name)?;
            let Ok(plan) = umm_deploy::build_plan(&game, &def, &p, root) else {
                continue;
            };
            if crate::games::unreal::logic_mods_twice(&plan.files) {
                out.push(f(
                    Level::Warn,
                    format!(
                        "Profile `{name}`: UE4SS and Interpose both on, so LogicMods may load \
                         twice"
                    ),
                ));
            }
        }
    }
    if def
        .def
        .loader
        .as_ref()
        .is_some_and(|l| l.kind == umm_gamedef::ME3_KIND)
        && crate::loaders::me3::find_me3(s.data.root()).is_none()
    {
        out.push(fixed(
            Level::Warn,
            "me3 is needed to start the game with its mods, and is not installed",
            Fix::DownloadTool(crate::Tool::Me3),
        ));
    }
    // WeiDU, for a WeiDU mod that comes without its installer.
    let no_installer = mods.iter().any(|m| {
        crate::patching::weidu::weidu_layout(m.files.keys().map(String::as_str))
            .is_some_and(|l| !l.has_setup)
    });
    if no_installer && s.weidu_exe(&def).is_none() {
        out.push(fixed(
            Level::Warn,
            "WeiDU is needed for a mod that comes without its installer, and is not here",
            Fix::DownloadTool(crate::Tool::Weidu),
        ));
    }
    // Frosty Mod Manager, which applies Frosty mods.
    let frosty_mods = mods
        .iter()
        .any(|m| m.files.keys().any(|f| crate::is_fbmod(f)));
    if frosty_mods && s.frosty_exe().is_none() {
        out.push(fixed(
            Level::Warn,
            "Frosty Mod Manager is needed for the Frosty mods, and is not here",
            Fix::DownloadTool(crate::Tool::Frosty),
        ));
    }
    if let Some(loader) = def.def.loader.as_ref().and_then(|l| l.source_mod()) {
        if !mods.iter().any(|m| m.id == loader) {
            out.push(fixed(
                Level::Warn,
                format!("Loader mod `{loader}` not installed"),
                Fix::ImportLoader(loader.to_string()),
            ));
        }
    }
    Ok(out)
}

/// How many installed mods passed the file check.
fn summary(clean: usize, n: usize, files: Verify) -> Finding {
    let message = match (n, files) {
        (0, _) => "No mods installed".to_string(),
        (n, Verify::Sizes) => format!("{clean}/{n} mods intact (sizes checked)"),
        (n, Verify::Contents) => format!("{clean}/{n} mods intact (contents checked)"),
    };
    f(if clean == n { Level::Ok } else { Level::Info }, message)
}
