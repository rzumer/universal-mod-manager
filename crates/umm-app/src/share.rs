//! Tauri commands for sharing profiles as r2modman codes and files.

use crate::commands::{blocking, Res};
use crate::dto::*;
use crate::thunderstore::progress_to;
use crate::AppState;
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_dialog::DialogExt;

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
