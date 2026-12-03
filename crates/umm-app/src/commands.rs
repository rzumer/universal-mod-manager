//! Tauri commands. Each maps onto one `Session` call and runs on a blocking worker thread,
//! so file hashing and copying never freeze the window.

use crate::dto::*;
use crate::AppState;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Runtime, State};
use tauri_plugin_dialog::DialogExt;
use umm_core::{Faults, ImportOptions, LoaderSetup, Profile, Session};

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
    Ok(s.status()?
        .into_iter()
        .map(|st| {
            let running = s.is_running(&st.def).unwrap_or(false);
            let workshop = s.workshop_known(&st.def);
            GameDto::new(st, running, workshop)
        })
        .collect())
}

#[tauri::command]
pub async fn list_games(state: State<'_, AppState>) -> Res<Vec<GameDto>> {
    blocking(&state, game_dtos).await
}

#[tauri::command]
pub async fn game_details(state: State<'_, AppState>, game: String) -> Res<GameDetails> {
    blocking(&state, move |s| {
        let g = game_dtos(s)?
            .into_iter()
            .find(|g| g.id == game)
            .ok_or_else(|| umm_core::CoreError::UnknownGame(game.clone()))?;
        let mut in_profiles = s.mod_profiles(&game)?;
        Ok(GameDetails {
            game: g,
            profiles: s.profiles(&game),
            mods: s
                .mods(&game)?
                .into_iter()
                .map(|m| {
                    let profiles = in_profiles.remove(&m.id).unwrap_or_default();
                    ModDto {
                        profiles,
                        ..m.into()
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

/// Keeps where Frosty Mod Manager is, for Frosty mods.
#[tauri::command]
pub async fn set_frosty_exe(state: State<'_, AppState>, path: String) -> Res<()> {
    blocking(&state, move |s| s.set_frosty_exe(Path::new(&path))).await
}

/// Opens Frosty Mod Manager, for its first run, where it asks for the game.
#[tauri::command]
pub async fn open_frosty(state: State<'_, AppState>) -> Res<()> {
    blocking(&state, move |s| s.open_frosty()).await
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
            return Err(format!("`{g}` is already running through UMM"));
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
    let mut steam = crate::steam::WebClient::new(app.clone());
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
        let mut steam = crate::steam::WebClient::new(app);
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
            out += &format!("\nGame `{game}`, game.toml:\n{}\n", def.trim_end());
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
            "`{g}` is running through UMM; move the data folder once it has closed"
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

/// A Workshop collection (its id or link), checked against the profile.
#[tauri::command]
pub async fn workshop_collection(
    state: State<'_, AppState>,
    game: String,
    profile: String,
    collection: String,
) -> Res<crate::dto::WorkshopCollectionDto> {
    blocking(&state, move |s| {
        Ok(s.workshop_collection(&game, &profile, &collection)?.into())
    })
    .await
}

/// Adds a Workshop collection's items to the profile.
#[tauri::command]
pub async fn add_workshop_collection(
    state: State<'_, AppState>,
    game: String,
    profile: String,
    collection: String,
) -> Res<crate::dto::CollectionAddedDto> {
    blocking(&state, move |s| {
        Ok(s.add_workshop_collection(&game, &profile, &collection)?
            .into())
    })
    .await
}

/// A new profile with a Workshop collection's items.
#[tauri::command]
pub async fn new_profile_from_collection(
    state: State<'_, AppState>,
    game: String,
    name: String,
    collection: String,
) -> Res<crate::dto::CollectionAddedDto> {
    blocking(&state, move |s| {
        Ok(s.new_profile_from_collection(&game, &name, &collection)?
            .into())
    })
    .await
}

/// Removes from the profile the items a collection no longer holds: how many.
#[tauri::command]
pub async fn remove_collection_dropped(
    state: State<'_, AppState>,
    game: String,
    profile: String,
    collection: String,
) -> Res<usize> {
    blocking(&state, move |s| {
        s.remove_collection_dropped(&game, &profile, &collection)
    })
    .await
}

/// A Steam game's subscribed and downloaded Workshop items (`refresh` asks Steam for their
/// details again; `base`: those of the game its mod loader app runs).
#[tauri::command]
pub async fn workshop_items(
    state: State<'_, AppState>,
    game: String,
    refresh: bool,
    base: Option<bool>,
) -> Res<WorkshopListDto> {
    blocking(&state, move |s| {
        Ok(s.workshop_items(&game, refresh, base.unwrap_or(false))?
            .into())
    })
    .await
}

/// Whether a Steam game has a Workshop (`null` when Steam could not be asked).
#[tauri::command]
pub async fn workshop_available(state: State<'_, AppState>, game: String) -> Res<Option<bool>> {
    blocking(&state, move |s| s.workshop_available(&game)).await
}

/// A search of a game's Steam Workshop: `sort` is `trend`, `subscribers`, `rating`, `recent`
/// or `updated`; `text` searches; `collections` searches collections rather than items.
#[derive(serde::Deserialize)]
pub struct WorkshopSearch {
    text: String,
    sort: String,
    tag: Option<String>,
    page: u32,
    #[serde(default)]
    collections: bool,
}

/// A page of the game's Steam Workshop (`base`: the Workshop of the game its mod loader app
/// runs).
#[tauri::command]
pub async fn workshop_browse(
    state: State<'_, AppState>,
    game: String,
    q: WorkshopSearch,
    base: Option<bool>,
) -> Res<WorkshopPageDto> {
    use umm_core::workshop::{WorkshopQuery, WorkshopSort};
    let WorkshopSearch {
        text,
        sort,
        tag,
        page,
        collections,
    } = q;
    let sort = match sort.as_str() {
        "subscribers" => WorkshopSort::MostSubscribed,
        "rating" => WorkshopSort::TopRated,
        "recent" => WorkshopSort::Recent,
        "updated" => WorkshopSort::Updated,
        _ => WorkshopSort::Trend,
    };
    let q = WorkshopQuery {
        text,
        sort,
        tag: tag.filter(|t| !t.is_empty()),
        page: page.max(1),
        collections,
    };
    blocking(&state, move |s| {
        Ok(s.workshop_browse(&game, &q, base.unwrap_or(false))?.into())
    })
    .await
}

/// Opens a Workshop item's page (`item`), or the game's Workshop (`base`: that of the game
/// its mod loader app runs), in the Steam client. The address is built here from numbers only.
#[tauri::command]
pub async fn open_workshop_page(
    state: State<'_, AppState>,
    game: String,
    item: Option<String>,
    base: Option<bool>,
) -> Res<()> {
    let url = blocking(&state, move |s| {
        let def = s.def(&game)?.def;
        let app = umm_core::workshop::workshop_app(&def, base.unwrap_or(false))?;
        match item {
            Some(i) if !i.is_empty() && i.chars().all(|c| c.is_ascii_digit()) => {
                Ok(umm_core::workshop::item_page(&i))
            }
            Some(i) => Err(umm_core::CoreError::Invalid(format!(
                "`{i}` is not a Workshop item id"
            ))),
            None => Ok(umm_core::workshop::workshop_page(app)),
        }
    })
    .await?;
    open_url(&url)
}

/// Opens a package's page on thunderstore.io in the default browser. The address is built
/// here from the game's community and the package's `Owner-Name`, both checked, so the
/// webview cannot open anything else.
#[tauri::command]
pub async fn open_package_page(
    state: State<'_, AppState>,
    game: String,
    full_name: String,
) -> Res<()> {
    let url = blocking(&state, move |s| {
        let def = s.def(&game)?.def;
        let community = def.community().ok_or_else(|| {
            umm_core::CoreError::Invalid(format!("{} has no Thunderstore community", def.name))
        })?;
        let plain = |t: &str, extra: char| {
            !t.is_empty()
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == extra)
        };
        let (owner, name) = full_name.split_once('-').unwrap_or_default();
        if !plain(community, '-') || !plain(owner, '_') || !plain(name, '_') {
            return Err(umm_core::CoreError::Invalid(format!(
                "`{full_name}` is not a Thunderstore package name"
            )));
        }
        Ok(format!(
            "https://thunderstore.io/c/{community}/p/{owner}/{name}/"
        ))
    })
    .await?;
    open_url(&url)
}

/// Opens a link in text UMM shows (release notes, a mod's description) in the default
/// browser: a web address only, never a file or another program's.
#[tauri::command]
pub fn open_link(url: String) -> Res<()> {
    let parsed: tauri::Url = url.parse().map_err(|e| format!("`{url}`: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(format!("`{url}` is not a web address"));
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

/// Installed Steam games, with their Thunderstore status and whether UMM already has each,
/// at once: their folders are not looked at (see [`steam_game_details`]).
#[tauri::command]
pub async fn steam_games(state: State<'_, AppState>) -> Res<SteamListDto> {
    blocking(&state, |s| {
        let list = s.steam_listing();
        Ok(SteamListDto {
            games: list.games.into_iter().map(Into::into).collect(),
            thunderstore_error: list.thunderstore_error,
        })
    })
    .await
}

/// These installed Steam games with what their folders say: engine and setup choices.
#[tauri::command]
pub async fn steam_game_details(
    state: State<'_, AppState>,
    app_ids: Vec<u32>,
) -> Res<Vec<SteamGameDto>> {
    blocking(&state, move |s| {
        Ok(s.steam_game_details(&app_ids)
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

/// Writes a drafted game definition for each pick. One failure does not stop the others.
#[tauri::command]
pub async fn add_steam_games(
    state: State<'_, AppState>,
    picks: Vec<SteamPick>,
) -> Res<Vec<AddedGameDto>> {
    blocking(&state, move |s| {
        Ok(picks
            .into_iter()
            .map(
                |SteamPick { app_id, setup }| match s.add_steam_game(app_id, setup) {
                    Ok(d) => AddedGameDto {
                        app_id,
                        ok: true,
                        message: format!("Added {} ({})", d.def.name, d.def.setup_label()),
                        id: Some(d.def.id),
                        name: Some(d.def.name),
                        notes: d.notes,
                    },
                    Err(e) => AddedGameDto {
                        app_id,
                        ok: false,
                        id: None,
                        name: None,
                        message: e.to_string(),
                        notes: Vec::new(),
                    },
                },
            )
            .collect())
    })
    .await
}

/// The game's mod loader setup and what it can switch to.
#[tauri::command]
pub async fn loader_choice(state: State<'_, AppState>, game: String) -> Res<LoaderChoiceDto> {
    blocking(&state, move |s| Ok(s.loader_choice(&game)?.into())).await
}

/// Switches the game's mod loader setup, written into its `game.toml`.
#[tauri::command]
pub async fn set_loader(
    state: State<'_, AppState>,
    game: String,
    setup: LoaderSetup,
) -> Res<LoaderChoiceDto> {
    blocking(&state, move |s| Ok(s.set_loader(&game, setup)?.into())).await
}

/// Opens a folder picker for "Add game manually" and describes the folder picked. `None` if
/// cancelled.
#[tauri::command]
pub async fn pick_game_folder<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Res<Option<FolderInfoDto>> {
    let folder = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(folder) = folder else {
        return Ok(None);
    };
    blocking(&state, move |s| {
        Ok(Some(s.inspect_game_folder(&folder)?.into()))
    })
    .await
}

/// Adds a game from the "Add game manually" form.
#[tauri::command]
pub async fn add_manual_game(
    state: State<'_, AppState>,
    folder: String,
    name: String,
    exe: String,
    setup: Option<LoaderSetup>,
) -> Res<AddedGameDto> {
    blocking(&state, move |s| {
        let d = s.add_manual_game(Path::new(&folder), &name, &exe, setup)?;
        Ok(AddedGameDto {
            app_id: 0,
            ok: true,
            message: format!("Added {} ({})", d.def.name, d.def.setup_label()),
            id: Some(d.def.id),
            name: Some(d.def.name),
            notes: d.notes,
        })
    })
    .await
}

/// A page of the game's Thunderstore packages, plus updates for what is installed.
#[tauri::command]
pub async fn ts_search(
    state: State<'_, AppState>,
    game: String,
    query: TsQueryDto,
) -> Res<TsPageDto> {
    blocking(&state, move |s| {
        let page = s.ts_search(&game, &query.into())?;
        Ok(TsPageDto {
            updates: s.ts_updates(&game)?,
            total: page.total,
            items: page.items.into_iter().map(Into::into).collect(),
            categories: page.categories,
            stale: page.stale,
            loader_package: page.loader_package,
            loader_installed: page.loader_installed,
            loader_name: page.loader_name,
            loader_warning: page.loader_warning,
            loader_suggestion: page.loader_suggestion,
        })
    })
    .await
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

/// Downloads the game's package list again. Returns whether Thunderstore could be reached.
#[tauri::command]
pub async fn ts_refresh(state: State<'_, AppState>, game: String) -> Res<bool> {
    blocking(&state, move |s| Ok(!s.ts_packages(&game, true)?.1)).await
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

fn progress_to<R: Runtime>(app: AppHandle<R>, game: String) -> impl FnMut(&str) {
    store_progress(app, "ts-progress", game)
}

/// What to do about pins in the way, as the interface names it: `downgrade` or `unpin`;
/// anything else asks.
fn pin_choice(choice: Option<&str>) -> umm_core::PinConflictChoice {
    match choice {
        Some("downgrade") => umm_core::PinConflictChoice::Downgrade,
        Some("unpin") => umm_core::PinConflictChoice::Unpin,
        _ => umm_core::PinConflictChoice::Ask,
    }
}

/// An install's report; pins in the way come back as its conflicts, for the interface to
/// ask what to do, with nothing installed.
fn ts_report(
    r: Result<umm_core::TsInstallReport, umm_core::CoreError>,
) -> Result<TsReportDto, umm_core::CoreError> {
    match r {
        Err(umm_core::CoreError::PinConflicts(c)) => Ok(TsReportDto::conflicts(c)),
        r => r.map(Into::into),
    }
}

/// Installs packages (`Owner-Name`, or `Owner-Name@1.2.3`) with their dependencies into the
/// profile. Progress arrives as `ts-progress` events.
#[tauri::command]
pub async fn ts_install<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    packages: Vec<String>,
    profile: String,
    choice: Option<String>,
) -> Res<TsReportDto> {
    blocking(&state, move |s| {
        let wanted: Vec<(String, Option<String>)> = packages
            .iter()
            .map(|p| match p.split_once('@') {
                Some((n, v)) => (n.to_string(), Some(v.to_string())),
                None => (p.clone(), None),
            })
            .collect();
        let mut progress = progress_to(app, game.clone());
        let choice = pin_choice(choice.as_deref());
        ts_report(s.ts_install(&game, &wanted, &profile, choice, &mut progress))
    })
    .await
}

/// Looks up a package by `Owner-Name`, including one the game's community does not list.
#[tauri::command]
pub async fn ts_lookup(state: State<'_, AppState>, game: String, name: String) -> Res<TsLookupDto> {
    blocking(&state, move |s| Ok(s.ts_lookup(&game, &name)?.into())).await
}

/// Installs a package the game's community does not list, after the interface has shown why.
#[tauri::command]
pub async fn ts_install_unlisted<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    name: String,
    version: Option<String>,
    profile: String,
    choice: Option<String>,
) -> Res<TsReportDto> {
    blocking(&state, move |s| {
        let mut progress = progress_to(app, game.clone());
        let choice = pin_choice(choice.as_deref());
        ts_report(s.ts_install_unlisted(&game, &name, version, &profile, choice, &mut progress))
    })
    .await
}

/// Updates the named packages, which then follow their latest version in the profile, or all
/// of them when none are named (the profile's pins stay).
#[tauri::command]
pub async fn ts_update<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    packages: Vec<String>,
    profile: String,
    choice: Option<String>,
) -> Res<TsReportDto> {
    blocking(&state, move |s| {
        let mut progress = progress_to(app, game.clone());
        let choice = pin_choice(choice.as_deref());
        ts_report(s.ts_update(&game, &packages, &profile, choice, &mut progress))
    })
    .await
}

/// Lifts the profile's pin on a package: it follows the latest installed version again.
/// Nothing is installed.
#[tauri::command]
pub async fn ts_unpin(
    state: State<'_, AppState>,
    game: String,
    name: String,
    profile: String,
) -> Res<()> {
    blocking(&state, move |s| s.ts_unpin(&game, &name, &profile)).await
}

/// Lifts every pin the profile has on a package: how many there were.
#[tauri::command]
pub async fn ts_unpin_all(state: State<'_, AppState>, game: String, profile: String) -> Res<usize> {
    blocking(&state, move |s| s.ts_unpin_all(&game, &profile)).await
}

/// A package's versions, newest first, as the profile sees them: the one it uses, its pin,
/// and the packages of the profile needing a newer one.
#[tauri::command]
pub async fn ts_versions(
    state: State<'_, AppState>,
    game: String,
    name: String,
    profile: String,
) -> Res<Vec<TsVersionDto>> {
    blocking(&state, move |s| {
        Ok(s.ts_versions(&game, &name, &profile)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

/// Pins the profile to a version of a package (older or newer), installing it with its
/// dependencies. Progress arrives as `ts-progress` events.
#[tauri::command]
pub async fn ts_install_version<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    name: String,
    version: String,
    profile: String,
    choice: Option<String>,
) -> Res<TsReportDto> {
    blocking(&state, move |s| {
        let mut progress = progress_to(app, game.clone());
        let choice = pin_choice(choice.as_deref());
        ts_report(s.ts_install_version(&game, &name, &version, &profile, choice, &mut progress))
    })
    .await
}

/// The stated dependencies the profile's enabled packages do not meet, to warn about.
#[tauri::command]
pub async fn ts_dependency_issues(
    state: State<'_, AppState>,
    game: String,
    profile: String,
) -> Res<Vec<DepIssueDto>> {
    blocking(&state, move |s| {
        Ok(s.ts_dependency_issues(&game, &profile)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

/// Installed packages that depend on the mod, to warn before removing it.
#[tauri::command]
pub async fn ts_dependents(
    state: State<'_, AppState>,
    game: String,
    mod_id: String,
) -> Res<Vec<String>> {
    blocking(&state, move |s| s.ts_dependents(&game, &mod_id)).await
}

/// What an export of the profile would hold, shown before anything is saved or uploaded.
#[tauri::command]
pub async fn profile_export_preview(
    state: State<'_, AppState>,
    game: String,
    profile: String,
) -> Res<ExportPreviewDto> {
    blocking(&state, move |s| {
        let e = s.profile_export(&game, &profile)?;
        Ok(ExportPreviewDto {
            mods: e.mods,
            files: e.files,
            left_out: e.left_out,
            size: e.r2z.len(),
        })
    })
    .await
}

/// Uploads the profile's export to Thunderstore and returns its code. The interface asks
/// first, since this publishes the mod list and configs.
#[tauri::command]
pub async fn profile_export_code(
    state: State<'_, AppState>,
    game: String,
    profile: String,
) -> Res<String> {
    blocking(&state, move |s| s.profile_export_code(&game, &profile)).await
}

/// Saves the profile's export as an `.r2z` file the user picks. `None` if cancelled.
#[tauri::command]
pub async fn profile_export_file<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    profile: String,
) -> Res<Option<String>> {
    let export = blocking(&state, {
        let (game, profile) = (game.clone(), profile.clone());
        move |s| s.profile_export(&game, &profile)
    })
    .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app
            .dialog()
            .file()
            .add_filter("r2modman profile", &["r2z"])
            .set_file_name(format!("{profile}.r2z"))
            .blocking_save_file();
        let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
            return Ok(None);
        };
        std::fs::write(&path, &export.r2z)
            .map_err(|e| format!("writing {}: {e}", path.display()))?;
        Ok(Some(path.display().to_string()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Imports a profile code into a new profile.
#[tauri::command]
pub async fn profile_import_code<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    code: String,
) -> Res<ImportDto> {
    blocking(&state, move |s| {
        let mut progress = progress_to(app, game.clone());
        Ok(s.profile_import_code(&game, &code, &mut progress)?.into())
    })
    .await
}

/// Imports an `.r2z` file the user picks into a new profile. `None` if cancelled.
#[tauri::command]
pub async fn profile_import_file<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
) -> Res<Option<ImportDto>> {
    let picker = app.clone();
    let path = tauri::async_runtime::spawn_blocking(move || {
        picker
            .dialog()
            .file()
            .add_filter("r2modman profile", &["r2z"])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(path) = path else { return Ok(None) };
    blocking(&state, move |s| {
        let mut progress = progress_to(app, game.clone());
        Ok(Some(
            s.profile_import_file(&game, &path, &mut progress)?.into(),
        ))
    })
    .await
}

fn current_exe() -> Res<PathBuf> {
    // Started from an AppImage, the program runs from a mount that changes every start: the
    // AppImage itself is what links should open.
    if let Some(image) = std::env::var_os("APPIMAGE").filter(|_| cfg!(target_os = "linux")) {
        return Ok(PathBuf::from(image));
    }
    std::env::current_exe().map_err(|e| format!("cannot find UMM's own program: {e}"))
}

/// Whether UMM handles the mod sites' install links (Thunderstore's and Nexus Mods'), or
/// which programs do.
#[tauri::command]
pub async fn link_handler(state: State<'_, AppState>) -> Res<LinkHandlerDto> {
    let exe = current_exe()?;
    blocking(&state, move |s| {
        Ok(match umm_core::system_registry() {
            Some(reg) => {
                let h = s.link_handler(reg.as_ref(), &exe);
                LinkHandlerDto {
                    supported: true,
                    ours: h.ours,
                    others: h.others,
                }
            }
            None => LinkHandlerDto {
                supported: false,
                ours: false,
                others: Vec::new(),
            },
        })
    })
    .await
}

/// Turns handling of every kind of install link on or off for this user.
#[tauri::command]
pub async fn set_link_handler(state: State<'_, AppState>, on: bool) -> Res<LinkHandlerDto> {
    let exe = current_exe()?;
    blocking(&state, move |s| {
        let reg = umm_core::system_registry()
            .ok_or_else(|| umm_core::CoreError::Invalid("not supported on this system".into()))?;
        let h = s.set_link_handler(reg.as_ref(), &exe, on)?;
        Ok(LinkHandlerDto {
            supported: true,
            ours: h.ours,
            others: h.others,
        })
    })
    .await
}

/// A link UMM was started with, once.
#[tauri::command]
pub fn take_pending_link(state: State<'_, AppState>) -> Option<String> {
    state.pending_link.lock().ok().and_then(|mut l| l.take())
}

/// The package an install link names, and the games it can go into.
#[tauri::command]
pub async fn resolve_link(state: State<'_, AppState>, url: String) -> Res<LinkDto> {
    blocking(&state, move |s| {
        let link = umm_core::parse_link(&url).ok_or_else(|| {
            umm_core::CoreError::Invalid(format!("not a Thunderstore install link: {url}"))
        })?;
        let games = s
            .link_games(&link)?
            .into_iter()
            .map(|(id, name)| LinkGameDto { id, name })
            .collect();
        Ok(LinkDto {
            full_name: link.full_name(),
            name: link.name,
            owner: link.owner,
            version: link.version,
            games,
        })
    })
    .await
}
