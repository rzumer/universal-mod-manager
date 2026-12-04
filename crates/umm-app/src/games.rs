//! Tauri commands for adding games: those Steam, GOG and the Epic Games Store have
//! installed, and folders the user picks, with the mod loader each is set up with.

use crate::commands::{blocking, Res};
use crate::dto::*;
use crate::AppState;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_dialog::DialogExt;
use umm_core::LoaderSetup;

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

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreGameDto {
    /// `GOG` or `Epic Games`.
    pub store: String,
    pub name: String,
    pub path: String,
    /// The exe its store says; else empty until its folder is looked at.
    pub exe: String,
    /// Absent until its folder is looked at.
    pub engine: Option<String>,
    pub defined_as: Option<String>,
}

/// What a game folder says, for a store game listed without it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderDetailsDto {
    pub path: String,
    pub engine: String,
    /// The likely exe, relative to the folder; empty when none was found.
    pub exe: String,
}

/// What these store games' folders say (engine, likely exe), looked at in parallel.
#[tauri::command]
pub async fn store_game_details(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Res<Vec<FolderDetailsDto>> {
    blocking(&state, move |s| {
        let folders: Vec<PathBuf> = paths.iter().map(Into::into).collect();
        Ok(s.folder_details(&folders)
            .into_iter()
            .zip(paths)
            .map(|(d, path)| FolderDetailsDto {
                path,
                engine: d.engine.label().to_string(),
                exe: d.exe,
            })
            .collect())
    })
    .await
}

/// Games GOG Galaxy and the Epic Games Launcher have installed; each is added like a game
/// added by hand, from its folder.
#[tauri::command]
pub async fn store_games(state: State<'_, AppState>) -> Res<Vec<StoreGameDto>> {
    blocking(&state, |s| {
        Ok(s.store_listing()
            .into_iter()
            .map(|l| StoreGameDto {
                store: l.game.store.label().to_string(),
                exe: umm_core::store_exe(&l.game).unwrap_or_default(),
                name: l.game.name,
                path: l.game.path.display().to_string(),
                engine: None,
                defined_as: l.defined_as,
            })
            .collect())
    })
    .await
}
