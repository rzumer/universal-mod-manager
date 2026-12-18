//! Tauri commands. Each maps onto one `Session` call and runs on a blocking worker thread,
//! so file hashing and copying never freeze the window.

use crate::dto::*;
use crate::AppState;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Runtime, State};
use tauri_plugin_dialog::DialogExt;
use umm_core::{Faults, ImportOptions, Profile, Session};

pub(crate) type Res<T> = Result<T, String>;

pub(crate) async fn blocking<T, F>(state: &State<'_, AppState>, f: F) -> Res<T>
where
    T: Send + 'static,
    F: FnOnce(&Session) -> Result<T, umm_core::CoreError> + Send + 'static,
{
    let session = Arc::clone(&state.session);
    tauri::async_runtime::spawn_blocking(move || {
        f(&session).map_err(|e| {
            crate::log::line(format_args!("error: {e}"));
            e.to_string()
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Reverts interrupted deployments, but that of `playing`, the game being played now: its
/// session restores the folder itself.
fn recovery_results(s: &Session, playing: Option<&str>) -> Vec<RecoveryDto> {
    s.recover_all_but(false, playing)
        .into_iter()
        .map(|(game, r)| match r {
            Ok(Some(rep)) => RecoveryDto {
                game,
                ok: true,
                message: "restored the game folder after an interrupted session".into(),
                report: Some(rep.into()),
            },
            Ok(None) => RecoveryDto {
                game,
                ok: true,
                message: "nothing to recover".into(),
                report: None,
            },
            Err(e) => RecoveryDto {
                game,
                ok: false,
                message: e.to_string(),
                report: None,
            },
        })
        .collect()
}

/// Called once when the window loads: reverts interrupted deployments (games still running are
/// skipped and reported) and lists invalid game definitions.
///
/// Loaded again (its WebView2 process died, see [`crate::webview`]), the window finds the game
/// being played, if any, which the session goes on with.
#[tauri::command]
pub async fn startup(state: State<'_, AppState>) -> Res<StartupDto> {
    let playing = state.active.lock().ok().and_then(|a| a.clone());
    blocking(&state, move |s| {
        let (_, errors) = s.defs();
        Ok(StartupDto {
            data_dir: s.data().root().display().to_string(),
            recovery: recovery_results(s, playing.as_deref()),
            playing,
            def_errors: errors.into_iter().map(|e| e.to_string()).collect(),
            upgraded: s.data().upgraded().map(|u| crate::dto::UpgradeDto {
                from: u.from,
                to: u.to,
                changes: u.changes.iter().map(|c| c.to_string()).collect(),
                backup: u.backup.display().to_string(),
            }),
        })
    })
    .await
}

#[tauri::command]
pub async fn recover_all(state: State<'_, AppState>) -> Res<Vec<RecoveryDto>> {
    let playing = state.active.lock().ok().and_then(|a| a.clone());
    blocking(&state, move |s| Ok(recovery_results(s, playing.as_deref()))).await
}

fn game_dtos(s: &Session) -> Result<Vec<GameDto>, umm_core::CoreError> {
    Ok(s.status()?.into_iter().map(|st| game_dto(s, st)).collect())
}

fn game_dto(s: &Session, st: umm_core::GameStatus) -> GameDto {
    let workshop = s.workshop_known(&st.def);
    GameDto::new(st, workshop)
}

#[tauri::command]
pub async fn list_games(state: State<'_, AppState>) -> Res<Vec<GameDto>> {
    blocking(&state, game_dtos).await
}

#[tauri::command]
pub async fn game_details(state: State<'_, AppState>, game: String) -> Res<GameDetails> {
    blocking(&state, move |s| {
        let g = game_dto(s, s.game_status(&game)?);
        let mut in_profiles = s.mod_profiles(&game)?;
        // A game whose mods are deployed as zips: a placement UMM guessed for its files loose
        // in the game folder means nothing.
        let zip_mods = s.zip_mods(&game)?;
        let zips = zip_mods.is_some();
        Ok(GameDetails {
            game: g,
            profiles: s.profiles(&game),
            mods: s
                .mods(&game)?
                .into_iter()
                .map(|m| {
                    let profiles = in_profiles.remove(&m.id).unwrap_or_default();
                    let dto: ModDto = m.into();
                    ModDto {
                        profiles,
                        placement: dto.placement.filter(|p| !zips || p.chosen),
                        ..dto
                    }
                })
                .collect(),
            data_dir: s.game_dir(&game).root().display().to_string(),
            helpers: s
                .def(&game)?
                .def
                .launch
                .map(|l| l.helpers)
                .unwrap_or_default(),
            frosty_mods: s.has_frosty_mods(&game)?,
            frosty_exe: s.frosty_exe().map(|p| p.display().to_string()),
            zip_mods,
            zip_mods_default: s.zip_mods_default(&game)?,
            tools: umm_core::Tool::ALL
                .into_iter()
                .map(|t| (t.id(), t.into()))
                .collect(),
        })
    })
    .await
}

#[tauri::command]
pub async fn get_profile(
    state: State<'_, AppState>,
    game: String,
    profile: String,
) -> Res<Profile> {
    blocking(&state, move |s| s.profile(&game, &profile)).await
}

#[tauri::command]
pub async fn save_profile(state: State<'_, AppState>, game: String, profile: Profile) -> Res<()> {
    blocking(&state, move |s| s.save_profile(&game, &profile)).await
}

#[tauri::command]
pub async fn create_profile(
    state: State<'_, AppState>,
    game: String,
    name: String,
    copy_from: Option<String>,
) -> Res<Profile> {
    blocking(&state, move |s| {
        s.create_profile(&game, &name, copy_from.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn delete_profile(
    state: State<'_, AppState>,
    game: String,
    profile: String,
) -> Res<Vec<String>> {
    blocking(&state, move |s| s.delete_profile(&game, &profile)).await
}

/// Renames a profile, with what UMM keeps for it.
#[tauri::command]
pub async fn rename_profile(
    state: State<'_, AppState>,
    game: String,
    profile: String,
    name: String,
) -> Res<Profile> {
    blocking(&state, move |s| s.rename_profile(&game, &profile, &name)).await
}

#[tauri::command]
pub async fn preview_plan(
    state: State<'_, AppState>,
    game: String,
    profile: String,
) -> Res<PlanDto> {
    blocking(&state, move |s| {
        let mut dto: PlanDto = s.plan(&game, &profile)?.into();
        dto.plugins = s.plugin_list_preview(&game, &profile)?.map(Into::into);
        dto.settings = s.ini_preview(&game)?.into_iter().map(Into::into).collect();
        Ok(dto)
    })
    .await
}

/// Opens a native picker. `kind` is "archive" (a .zip, .7z or .rar), "exe" (a program) or
/// "folder".
#[tauri::command]
pub async fn pick_path<R: Runtime>(app: AppHandle<R>, kind: String) -> Res<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let d = app.dialog().file();
        let picked = if kind == "folder" {
            d.blocking_pick_folder()
        } else if kind == "exe" {
            d.add_filter("Program", &["exe"]).blocking_pick_file()
        } else {
            d.add_filter("Mod archive", &["zip", "7z", "rar"])
                .blocking_pick_file()
        };
        picked
            .and_then(|p| p.into_path().ok())
            .map(|p| p.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_mod(
    state: State<'_, AppState>,
    game: String,
    path: String,
    profile: String,
    id: Option<String>,
) -> Res<ModDto> {
    blocking(&state, move |s| {
        let opts = ImportOptions {
            id: id.filter(|i| !i.trim().is_empty()),
            unwrap: true,
            ..Default::default()
        };
        s.import(&game, Path::new(&path), opts, &profile)
            .map(Into::into)
    })
    .await
}

/// Where a mod's files go under `placement` (default: its own), file by file.
#[tauri::command]
pub async fn placement_view(
    state: State<'_, AppState>,
    game: String,
    id: String,
    placement: Option<crate::dto::PlacementDto>,
) -> Res<crate::dto::PlacementViewDto> {
    blocking(&state, move |s| {
        s.placement_view(&game, &id, placement.map(Into::into))
            .map(Into::into)
    })
    .await
}

/// Names and describes a mod imported by hand; a blank description clears it.
#[tauri::command]
pub async fn set_mod_info(
    state: State<'_, AppState>,
    game: String,
    id: String,
    name: String,
    description: Option<String>,
) -> Res<ModDto> {
    blocking(&state, move |s| {
        s.set_mod_info(&game, &id, &name, description.as_deref())
            .map(Into::into)
    })
    .await
}

/// Saves where a mod's files go; `None` goes back to UMM's suggestion.
#[tauri::command]
pub async fn set_placement(
    state: State<'_, AppState>,
    game: String,
    id: String,
    placement: Option<crate::dto::PlacementDto>,
) -> Res<ModDto> {
    blocking(&state, move |s| {
        s.set_placement(&game, &id, placement.map(Into::into))
            .map(Into::into)
    })
    .await
}

/// Allows a mod to replace a protected game file (its path in the game folder), or takes
/// that back.
#[tauri::command]
pub async fn allow_replace(
    state: State<'_, AppState>,
    game: String,
    id: String,
    target: String,
    allow: bool,
) -> Res<ModDto> {
    blocking(&state, move |s| {
        s.allow_replace(&game, &id, &target, allow).map(Into::into)
    })
    .await
}

#[tauri::command]
pub async fn remove_mod(state: State<'_, AppState>, game: String, id: String) -> Res<()> {
    blocking(&state, move |s| s.remove_mod(&game, &id)).await
}

/// Removes a mod from a profile, deleting it when no other profile has it: `true` then.
#[tauri::command]
pub async fn remove_from_profile(
    state: State<'_, AppState>,
    game: String,
    profile: String,
    id: String,
) -> Res<bool> {
    blocking(&state, move |s| s.remove_from_profile(&game, &profile, &id)).await
}

#[tauri::command]
pub async fn set_install_path(state: State<'_, AppState>, game: String, path: String) -> Res<()> {
    blocking(&state, move |s| s.set_install_path(&game, Path::new(&path))).await
}

/// Opens Frosty Mod Manager, for its first run, where it asks for the game.
#[tauri::command]
pub async fn open_frosty(state: State<'_, AppState>) -> Res<()> {
    blocking(&state, move |s| s.open_frosty()).await
}

/// Looks the game up by its name on the mod sites it has no page set for and was not looked
/// up on before, saving the pages found: the sites it has a page for.
#[tauri::command]
pub async fn match_site_pages(state: State<'_, AppState>, game: String) -> Res<Vec<&'static str>> {
    blocking(&state, move |s| s.match_site_pages(&game)).await
}

/// Sets the folder each mod is deployed into as a zip (`""`: as files; `None`: as UMM knows
/// the game): the folder now used, if any.
#[tauri::command]
pub async fn set_zip_mods(
    state: State<'_, AppState>,
    game: String,
    folder: Option<String>,
) -> Res<Option<String>> {
    blocking(&state, move |s| {
        s.set_zip_mods(&game, folder.as_deref())?;
        s.zip_mods(&game)
    })
    .await
}

/// Sets the programs started with the game (full paths, in order): the list kept.
#[tauri::command]
pub async fn set_helpers(
    state: State<'_, AppState>,
    game: String,
    helpers: Vec<String>,
) -> Res<Vec<String>> {
    blocking(&state, move |s| {
        Ok(s.set_helpers(&game, &helpers)?
            .launch
            .map(|l| l.helpers)
            .unwrap_or_default())
    })
    .await
}

/// Starts a launch on its own thread and returns at once. Progress arrives as `session`
/// events; the last one is `finished` or `failed`.
#[tauri::command]
pub async fn launch<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    profile: String,
) -> Res<()> {
    {
        let mut active = state.active.lock().map_err(|e| e.to_string())?;
        if let Some(g) = active.as_ref() {
            return Err(format!("\"{g}\" is already running through UMM"));
        }
        *active = Some(game.clone());
    }
    state.stop.store(false, Ordering::SeqCst);
    state.skip_downloads.store(false, Ordering::SeqCst);
    let session = Arc::clone(&state.session);
    let active = Arc::clone(&state.active);
    let stop = Arc::clone(&state.stop);
    let skip = Arc::clone(&state.skip_downloads);
    // Workshop subscriptions the session needs changed, as the user, through UMM's Steam window.
    let mut steam = crate::workshop::WebClient::new(app.clone());
    std::thread::spawn(move || {
        let emit = |e: SessionEvent| {
            crate::log::line(format_args!(
                "session: {}",
                serde_json::to_string(&e).unwrap_or_default()
            ));
            let _ = app.emit("session", e);
        };
        crate::log::line(format_args!("launching {game} with profile {profile}"));
        let stop_fn = || stop.load(Ordering::SeqCst);
        let skip_fn = || skip.load(Ordering::SeqCst);
        let result = session.launch_with(
            &game,
            &profile,
            Some(&mut steam),
            &skip_fn,
            &stop_fn,
            &mut |e| emit(SessionEvent::from_launch(&game, e)),
        );
        if let Ok(mut a) = active.lock() {
            *a = None;
        }
        match result {
            Ok(o) => emit(SessionEvent::Finished {
                game: game.clone(),
                abandoned: o.abandoned,
                appeared: o.game_appeared,
                seconds: o.played.as_secs(),
            }),
            Err(e) => emit(SessionEvent::Failed {
                game: game.clone(),
                message: e.to_string(),
            }),
        }
    });
    Ok(())
}

/// A game whose Workshop subscriptions from a session are still to restore, and why they could
/// not be (`message`), or that they now are (`restored`).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionsDto {
    pub game: String,
    pub restored: bool,
    pub message: Option<String>,
}

/// Restores the Workshop subscriptions sessions left changed (UMM closed during one, or Steam
/// unreachable after it): the game's, or with none every game's. A game being played is left
/// to its session.
#[tauri::command]
pub async fn restore_subscriptions<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: Option<String>,
) -> Res<Vec<SubscriptionsDto>> {
    let active = Arc::clone(&state.active);
    blocking(&state, move |s| {
        let mut steam = crate::workshop::WebClient::new(app);
        let games = match game {
            Some(g) => vec![g],
            None => s.games_with_pending_subscriptions(),
        };
        let playing = active.lock().ok().and_then(|a| a.clone());
        Ok(games
            .into_iter()
            .filter(|g| s.subscriptions_pending(g) && playing.as_deref() != Some(g.as_str()))
            .map(|g| {
                let r = s.restore_subscriptions(&g, Some(&mut steam));
                let message = match &r {
                    Ok(Some(r)) => r.failed.first().map(|f| f.1.clone()),
                    Ok(None) => None,
                    Err(e) => Some(e.to_string()),
                };
                SubscriptionsDto {
                    restored: !s.subscriptions_pending(&g),
                    game: g,
                    message,
                }
            })
            .collect())
    })
    .await
}

/// Launches without waiting longer for Steam to download the Workshop items subscribed to for
/// the session.
#[tauri::command]
pub fn skip_downloads(state: State<'_, AppState>) {
    state.skip_downloads.store(true, Ordering::SeqCst);
}

/// Stops waiting for the game. Its mods stay deployed until it exits and recovery runs.
#[tauri::command]
pub fn stop_waiting(state: State<'_, AppState>) {
    state.stop.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub async fn revert(
    state: State<'_, AppState>,
    game: String,
    discard_if_missing: bool,
) -> Res<Option<ReportDto>> {
    blocking(&state, move |s| {
        Ok(s.revert(&game, discard_if_missing, &mut Faults::none())?
            .map(Into::into))
    })
    .await
}

/// The game's health checks. Installed mods' files are checked by size, or read in full when
/// `verify` is set: that reads every byte of every mod, so only when asked.
#[tauri::command]
pub async fn doctor(
    state: State<'_, AppState>,
    game: String,
    verify: Option<bool>,
) -> Res<Vec<FindingDto>> {
    let files = if verify.unwrap_or(false) {
        umm_core::Verify::Contents
    } else {
        umm_core::Verify::Sizes
    };
    blocking(&state, move |s| {
        Ok(s.doctor(&game, files)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

/// What to attach to a bug report: UMM's version and system, the data folder, the game's
/// definition and health checks, and the end of the log.
#[tauri::command]
pub async fn diagnostics(state: State<'_, AppState>, game: Option<String>) -> Res<String> {
    blocking(&state, move |s| {
        let mut out = format!(
            "UMM {} on {} {}\nData folder: {}\n",
            umm_core::update::CURRENT_VERSION,
            std::env::consts::OS,
            std::env::consts::ARCH,
            s.data().root().display()
        );
        if let Some(game) = game {
            let def = std::fs::read_to_string(s.game_dir(&game).def_path())
                .unwrap_or_else(|e| format!("(cannot be read: {e})"));
            out += &format!("\nGame \"{game}\", game.toml:\n{}\n", def.trim_end());
            out += "\nHealth check:\n";
            match s.doctor(&game, umm_core::Verify::Sizes) {
                Ok(findings) => {
                    for f in findings {
                        out += &format!("- {:?}: {}\n", f.level, f.message);
                    }
                }
                Err(e) => out += &format!("- (failed: {e})\n"),
            }
        }
        out += &format!("\nLog (last lines):\n{}\n", crate::log::tail(150));
        Ok(out)
    })
    .await
}

/// Moves UMM's data folder, then restarts UMM so that everything uses the new place.
#[tauri::command]
pub async fn move_data_folder<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    path: String,
) -> Res<()> {
    if let Some(g) = state.active.lock().map_err(|e| e.to_string())?.as_ref() {
        return Err(format!(
            "\"{g}\" is running through UMM; move the data folder once it has closed"
        ));
    }
    blocking(&state, move |s| s.move_data(Path::new(&path))).await?;
    app.restart()
}

#[tauri::command]
pub async fn delete_game_data(state: State<'_, AppState>, game: String) -> Res<()> {
    blocking(&state, move |s| s.delete_game_data(&game)).await
}

/// Shows a folder in the system file manager. Folders only: passing a file to the shell
/// could run it.
#[tauri::command]
pub fn open_folder(path: String) -> Res<()> {
    let p = PathBuf::from(&path);
    if !p.is_dir() {
        return Err(format!("{path} is not a folder"));
    }
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(&p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Opens a link in text UMM shows (release notes, a mod's description) in the default
/// browser: a web address only, never a file or another program's.
#[tauri::command]
pub fn open_link(url: String) -> Res<()> {
    let parsed: tauri::Url = url.parse().map_err(|e| format!("\"{url}\": {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(format!("\"{url}\" is not a web address"));
    }
    open_url(parsed.as_str())
}

/// Opens a web page in the default browser. Callers check the URL first.
pub(crate) fn open_url(url: &str) -> Res<()> {
    // Windows: the URL handler opens the default browser. `explorer <url>` does not do this
    // for an address with a query string (`?tab=api`); it opens the Documents folder instead.
    // The URL goes as its own argument, with no shell parsing it.
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Closes the app even though a game is running; its mods are reverted on the next start.
#[tauri::command]
pub fn quit_anyway<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>) {
    state.stop.store(true, Ordering::SeqCst);
    app.exit(0);
}

/// A game's icon (Steam's, else its exe's), as a `data:` URL; `None` when it has none.
#[tauri::command]
pub async fn game_icon(state: State<'_, AppState>, game: String) -> Res<Option<String>> {
    blocking(&state, move |s| s.game_icon(&game)).await
}

/// A game's artwork from Steam's library, for behind its title, as a `data:` URL; `None` when
/// it has none.
#[tauri::command]
pub async fn game_art(state: State<'_, AppState>, game: String) -> Res<Option<String>> {
    blocking(&state, move |s| s.game_art(&game)).await
}

/// A mod's icon (its Thunderstore package's, or its Nexus Mods picture), as a `data:` URL;
/// `None` when it has none.
#[tauri::command]
pub async fn mod_icon(state: State<'_, AppState>, game: String, id: String) -> Res<Option<String>> {
    blocking(&state, move |s| s.mod_icon(&game, &id)).await
}

/// What a mod's site says about it, for the Mods tab's details panel: its description, and
/// what it requires where the site lists that. Read from the site each time (Nexus Mods,
/// GameBanana, mod.io); a Thunderstore package's from what UMM stored.
#[tauri::command]
pub async fn mod_about(state: State<'_, AppState>, game: String, id: String) -> Res<ModAboutDto> {
    blocking(&state, move |s| Ok(s.mod_about(&game, &id)?.into())).await
}

/// The same for a mod shown in a site's tab, installed or not: `site` is `nexus`,
/// `gamebanana` or `modio`, and `mod_id` its number there.
#[tauri::command]
pub async fn site_mod_about(
    state: State<'_, AppState>,
    game: String,
    site: String,
    mod_id: u64,
) -> Res<ModAboutDto> {
    let m = match site.as_str() {
        "nexus" => umm_core::SiteMod::Nexus(mod_id),
        "gamebanana" => umm_core::SiteMod::GameBanana(mod_id),
        "modio" => umm_core::SiteMod::ModIo(mod_id),
        _ => return Err(format!("UMM does not read mods' details from {site}")),
    };
    blocking(&state, move |s| Ok(s.site_mod_about(&game, m)?.into())).await
}

/// Sends a store's install progress for `game` to the interface as `event` (`ts-progress`,
/// `nexus-progress`).
pub(crate) fn store_progress<R: Runtime>(
    app: AppHandle<R>,
    event: &'static str,
    game: String,
) -> impl FnMut(&str) {
    move |m: &str| {
        let _ = app.emit(
            event,
            StoreProgressDto {
                game: game.clone(),
                message: m.to_string(),
            },
        );
    }
}
