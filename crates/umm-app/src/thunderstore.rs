//! Tauri commands for Thunderstore: searching a game's community, installing and updating
//! its packages, and their pins.

use crate::commands::{blocking, open_url, store_progress, Res};
use crate::dto::*;
use crate::AppState;
use tauri::{AppHandle, Runtime, State};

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

/// Downloads the game's package list again. Returns whether Thunderstore could be reached.
#[tauri::command]
pub async fn ts_refresh(state: State<'_, AppState>, game: String) -> Res<bool> {
    blocking(&state, move |s| Ok(!s.ts_packages(&game, true)?.1)).await
}

pub(crate) fn progress_to<R: Runtime>(app: AppHandle<R>, game: String) -> impl FnMut(&str) {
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

/// Every installed package's description and stated dependencies, at the versions the
/// profile uses, for the Mods tab's details panel.
#[tauri::command]
pub async fn ts_dependency_graph(
    state: State<'_, AppState>,
    game: String,
    profile: String,
) -> Res<Vec<TsPackageDepsDto>> {
    blocking(&state, move |s| {
        Ok(s.ts_dependency_graph(&game, &profile)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

/// One package, installed or not, as the graph above has it (asking Thunderstore for the
/// dependencies of one not installed): for the details panel of the Thunderstore tab.
#[tauri::command]
pub async fn ts_package_deps(
    state: State<'_, AppState>,
    game: String,
    profile: String,
    full_name: String,
) -> Res<TsPackageDepsDto> {
    blocking(&state, move |s| {
        Ok(s.ts_package_deps(&game, &profile, &full_name)?.into())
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

/// What Thunderstore's list says now of the packages named: when each was last updated, and
/// whether it is deprecated.
#[tauri::command]
pub async fn ts_listings(
    state: State<'_, AppState>,
    game: String,
    names: Vec<String>,
) -> Res<Vec<TsListingDto>> {
    blocking(&state, move |s| {
        Ok(s.ts_listings(&game, &names)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

/// The address of a package's page on thunderstore.io, built from the game's community and the
/// package's `Owner-Name`, both checked.
#[tauri::command]
pub async fn package_page_url(
    state: State<'_, AppState>,
    game: String,
    full_name: String,
) -> Res<String> {
    blocking(&state, move |s| {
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
                "\"{full_name}\" is not a Thunderstore package name"
            )));
        }
        Ok(format!(
            "https://thunderstore.io/c/{community}/p/{owner}/{name}/"
        ))
    })
    .await
}

/// Opens a package's page on thunderstore.io in the default browser. The address is built
/// here (see `package_page_url`), so the webview cannot open anything else.
#[tauri::command]
pub async fn open_package_page(
    state: State<'_, AppState>,
    game: String,
    full_name: String,
) -> Res<()> {
    open_url(&package_page_url(state, game, full_name).await?)
}
