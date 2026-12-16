//! Tauri commands for mod.io, with the user's own API key.

use crate::commands::{blocking, store_progress, Res};
use crate::dto::SiteInstallDto;
use crate::AppState;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Runtime, State};
use umm_core::{
    ModIoGame, ModIoRequiredOutcome, ModIoSearch, ModIoSort, ModIoUpdateState, Session,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoKeyDto {
    /// A key is saved.
    pub set: bool,
    /// Where the user makes one.
    pub key_url: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoGameDto {
    /// `None`: UMM does not know the game's mod.io game.
    pub game_id: Option<u64>,
    pub name: Option<String>,
    pub url: Option<String>,
    /// Found by name, not saved in `game.toml` yet.
    pub guessed: bool,
}

impl From<Option<ModIoGame>> for ModIoGameDto {
    fn from(g: Option<ModIoGame>) -> Self {
        match g {
            Some(g) => ModIoGameDto {
                game_id: Some(g.game_id),
                name: g.name,
                url: g.url,
                guessed: g.guessed,
            },
            None => ModIoGameDto {
                game_id: None,
                name: None,
                url: None,
                guessed: false,
            },
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoGameChoiceDto {
    pub game_id: u64,
    pub name: String,
    pub icon: Option<String>,
    pub url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoQueryDto {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub sort: String,
    #[serde(default = "first_page")]
    pub page: u32,
    #[serde(default)]
    pub installed: bool,
}

fn first_page() -> u32 {
    1
}

fn sort(s: &str) -> ModIoSort {
    match s {
        "popular" => ModIoSort::Popular,
        "rating" => ModIoSort::Rating,
        "updated" => ModIoSort::Updated,
        "newest" => ModIoSort::Newest,
        "name" => ModIoSort::Name,
        _ => ModIoSort::Downloads,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoItemDto {
    pub mod_id: u64,
    pub name: String,
    pub author: Option<String>,
    pub summary: String,
    pub logo: Option<String>,
    pub url: String,
    pub downloads: u64,
    pub subscribers: u64,
    pub rating: Option<String>,
    /// Unix time.
    pub updated: u64,
    pub mature: bool,
    pub tags: Vec<String>,
    /// The live file's version; `None` for a mod with no file.
    pub version: Option<String>,
    pub file_id: Option<u64>,
    /// Versions installed.
    pub installed: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoPageDto {
    pub total: u64,
    pub items: Vec<ModIoItemDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoFileDto {
    pub file_id: u64,
    pub name: String,
    pub version: Option<String>,
    pub changelog: String,
    pub size: u64,
    /// Unix time.
    pub added: u64,
    pub clean: Option<bool>,
    /// The platforms it is for, when not Windows or Linux.
    pub platform: Option<String>,
    /// The file installed.
    pub installed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoRequiresDto {
    pub mod_id: u64,
    pub name: String,
    pub url: String,
    /// The UMM mod holding it, when installed.
    pub installed: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoFilesDto {
    pub mod_id: u64,
    pub name: String,
    pub author: Option<String>,
    pub text: String,
    pub url: String,
    /// The live file.
    pub live_file_id: Option<u64>,
    pub files: Vec<ModIoFileDto>,
    pub requires: Vec<ModIoRequiresDto>,
    /// The UMM mod holding it, when installed.
    pub installed: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoUpdateDto {
    pub id: String,
    pub name: String,
    pub mod_id: u64,
    pub file_id: u64,
    pub version: Option<String>,
    /// `current`, `newer` or `gone`.
    pub state: &'static str,
    pub new_file_id: Option<u64>,
    pub new_version: Option<String>,
}

fn key_dto(s: &Session) -> ModIoKeyDto {
    ModIoKeyDto {
        set: s.modio_key().is_some(),
        key_url: umm_sources::modio::KEY_URL,
    }
}

/// Whether a mod.io API key is saved, and where to make one.
#[tauri::command]
pub async fn modio_key(state: State<'_, AppState>) -> Res<ModIoKeyDto> {
    blocking(&state, move |s| Ok(key_dto(s))).await
}

/// Saves the user's mod.io API key once mod.io accepts it (`None` forgets it).
#[tauri::command]
pub async fn set_modio_key(state: State<'_, AppState>, key: Option<String>) -> Res<ModIoKeyDto> {
    blocking(&state, move |s| {
        s.set_modio_key(key.as_deref())?;
        Ok(key_dto(s))
    })
    .await
}

/// The game's mod.io game, set or found by name.
#[tauri::command]
pub async fn modio_game(state: State<'_, AppState>, game: String) -> Res<ModIoGameDto> {
    blocking(&state, move |s| Ok(s.modio_game(&game)?.into())).await
}

#[tauri::command]
pub async fn modio_find_games(
    state: State<'_, AppState>,
    name: String,
) -> Res<Vec<ModIoGameChoiceDto>> {
    blocking(&state, move |s| {
        Ok(s.modio_find_games(&name)?
            .into_iter()
            .map(|g| ModIoGameChoiceDto {
                game_id: g.id,
                name: g.name,
                icon: g.icon_url,
                url: g.url,
            })
            .collect())
    })
    .await
}

/// Saves the game's mod.io game (`None` forgets it).
#[tauri::command]
pub async fn set_modio_game(
    state: State<'_, AppState>,
    game: String,
    game_id: Option<u64>,
) -> Res<ModIoGameDto> {
    blocking(&state, move |s| {
        s.set_modio_game(&game, game_id)?;
        Ok(s.modio_game(&game)?.into())
    })
    .await
}

#[tauri::command]
pub async fn modio_search(
    state: State<'_, AppState>,
    game: String,
    query: ModIoQueryDto,
) -> Res<ModIoPageDto> {
    blocking(&state, move |s| {
        let page = s.modio_search(
            &game,
            &ModIoSearch {
                text: query.text,
                sort: sort(&query.sort),
                page: query.page.max(1),
                per_page: 20,
            },
            query.installed,
        )?;
        Ok(ModIoPageDto {
            total: page.total,
            items: page
                .items
                .into_iter()
                .map(|it| {
                    let m = it.summary;
                    ModIoItemDto {
                        version: m
                            .file
                            .as_ref()
                            .map(|f| f.version.clone().unwrap_or_else(|| f.name.clone())),
                        file_id: m.file.as_ref().map(|f| f.file_id),
                        mod_id: m.mod_id,
                        name: m.name,
                        author: m.author,
                        summary: m.summary,
                        logo: m.logo_url,
                        url: m.url,
                        downloads: m.downloads,
                        subscribers: m.subscribers,
                        rating: m.rating,
                        updated: m.updated,
                        mature: m.mature,
                        tags: m.tags,
                        installed: it
                            .installed
                            .into_iter()
                            .map(|(id, v)| v.unwrap_or(id))
                            .collect(),
                    }
                })
                .collect(),
        })
    })
    .await
}

/// A mod's description, files and the mods it requires, with what is installed.
#[tauri::command]
pub async fn modio_files(
    state: State<'_, AppState>,
    game: String,
    mod_id: u64,
) -> Res<ModIoFilesDto> {
    blocking(&state, move |s| {
        let f = s.modio_files(&game, mod_id)?;
        let d = f.details;
        let installed_file = f.installed.as_ref().map(|(id, _)| *id);
        Ok(ModIoFilesDto {
            mod_id: d.summary.mod_id,
            name: d.summary.name,
            author: d.summary.author,
            text: d.text,
            url: d.summary.url,
            live_file_id: d.summary.file.map(|x| x.file_id),
            files: d
                .files
                .into_iter()
                .map(|x| ModIoFileDto {
                    installed: installed_file == Some(x.file_id),
                    file_id: x.file_id,
                    name: x.name,
                    version: x.version,
                    changelog: x.changelog,
                    size: x.size,
                    added: x.added,
                    clean: x.clean,
                    platform: x.platform,
                })
                .collect(),
            requires: d
                .dependencies
                .into_iter()
                .zip(f.requires_installed)
                .map(|(r, installed)| ModIoRequiresDto {
                    mod_id: r.mod_id,
                    name: r.name,
                    url: r.url,
                    installed,
                })
                .collect(),
            installed: f.installed.map(|(_, id)| id),
        })
    })
    .await
}

/// What an install did: the mod's own install, and each mod it requires that UMM installed,
/// turned on, or could not install.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoInstallDto {
    #[serde(flatten)]
    pub install: SiteInstallDto,
    pub required: Vec<ModIoRequiredDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIoRequiredDto {
    pub name: String,
    pub id: Option<String>,
    /// `installed`, `turnedOn`, `unavailable` (gone from mod.io, or no file) or `failed`.
    pub outcome: &'static str,
    pub error: Option<String>,
}

/// Downloads one file of a mod and installs it into the profile, after the mods it requires.
/// Progress arrives as `modio-progress` events.
#[tauri::command]
pub async fn modio_install<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    mod_id: u64,
    file_id: u64,
    profile: String,
) -> Res<ModIoInstallDto> {
    blocking(&state, move |s| {
        let mut progress = store_progress(app, "modio-progress", game.clone());
        let r = s.modio_install(&game, mod_id, file_id, &profile, &mut progress)?;
        Ok(ModIoInstallDto {
            install: r.report.into(),
            required: r.required.into_iter().map(required_dto).collect(),
        })
    })
    .await
}

/// Installs the mods an installed mod.io mod requires that the profile is missing, and turns
/// on those installed but off. Progress arrives as `modio-progress` events.
#[tauri::command]
pub async fn modio_install_requirements<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    mod_id: String,
    profile: String,
) -> Res<Vec<ModIoRequiredDto>> {
    blocking(&state, move |s| {
        let mut progress = store_progress(app, "modio-progress", game.clone());
        Ok(
            s.modio_install_requirements(&game, &mod_id, &profile, &mut progress)?
                .into_iter()
                .map(required_dto)
                .collect(),
        )
    })
    .await
}

fn required_dto(x: umm_core::ModIoRequired) -> ModIoRequiredDto {
    let (outcome, error) = match x.outcome {
        ModIoRequiredOutcome::Installed => ("installed", None),
        ModIoRequiredOutcome::TurnedOn => ("turnedOn", None),
        ModIoRequiredOutcome::Unavailable => ("unavailable", None),
        ModIoRequiredOutcome::Failed(e) => ("failed", Some(e)),
    };
    ModIoRequiredDto {
        name: x.name,
        id: x.id,
        outcome,
        error,
    }
}

/// Each installed mod.io mod, and whether a newer file of it is live.
#[tauri::command]
pub async fn modio_updates(state: State<'_, AppState>, game: String) -> Res<Vec<ModIoUpdateDto>> {
    blocking(&state, move |s| {
        Ok(s.modio_updates(&game)?
            .into_iter()
            .map(|u| {
                let (state, new_file_id, new_version) = match u.state {
                    ModIoUpdateState::Current => ("current", None, None),
                    ModIoUpdateState::Newer { file_id, version } => {
                        ("newer", Some(file_id), Some(version))
                    }
                    ModIoUpdateState::Gone => ("gone", None, None),
                };
                ModIoUpdateDto {
                    id: u.id,
                    name: u.name,
                    mod_id: u.mod_id,
                    file_id: u.file_id,
                    version: u.version,
                    state,
                    new_file_id,
                    new_version,
                }
            })
            .collect())
    })
    .await
}
