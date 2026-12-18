//! Tauri commands for UMM's own updates: checking GitHub for a newer release, its notes, and
//! installing it (Windows: its installer, downloaded and checked, then UMM closes for it).

use crate::commands::{blocking, open_url, Res};
use crate::AppState;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime, State};
use umm_core::update::{Release, CURRENT_VERSION};

/// Where UMM's releases are; the release page opened must be one of them.
const RELEASES_PAGE: &str = "https://github.com/rzumer/universal-mod-manager/releases/";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDto {
    pub current: String,
    /// The newer release, if there is one.
    pub version: Option<String>,
    /// What changed since the version running: each newer release's notes (Markdown), the
    /// newest first.
    pub notes: Vec<NotesDto>,
    /// Whether UMM can install it itself (an installer for this system); otherwise its page
    /// is opened to download it.
    pub installable: bool,
    pub size: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesDto {
    pub version: String,
    pub text: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct UpdateProgress {
    done: u64,
    total: Option<u64>,
}

/// Checks GitHub for a newer release (with `prerelease`, a pre-release too); remembers it for
/// the other commands.
#[tauri::command]
pub async fn check_update(state: State<'_, AppState>, prerelease: Option<bool>) -> Res<UpdateDto> {
    let found = state.update.clone();
    let webview2 = state.webview2;
    blocking(&state, move |s| {
        let r = s.check_update(prerelease.unwrap_or(false), webview2)?;
        let dto = UpdateDto {
            current: CURRENT_VERSION.to_string(),
            version: r.as_ref().map(|r| r.version.clone()),
            notes: r.as_ref().map_or_else(Vec::new, |r| {
                r.notes
                    .iter()
                    .map(|n| NotesDto {
                        version: n.version.clone(),
                        text: n.text.clone(),
                    })
                    .collect()
            }),
            installable: r.as_ref().is_some_and(|r| r.installer.is_some()),
            size: r
                .as_ref()
                .and_then(|r| r.installer.as_ref())
                .map_or(0, |i| i.size),
        };
        *found
            .lock()
            .map_err(|_| umm_core::CoreError::Invalid("update state".into()))? = r;
        Ok(dto)
    })
    .await
}

/// The version running.
#[tauri::command]
pub fn app_version() -> String {
    CURRENT_VERSION.to_string()
}

/// Whether this is a development build, which does not update itself.
#[tauri::command]
pub fn dev_build() -> bool {
    umm_core::update::is_dev_build()
}

/// The window's own theme (its title bar), as chosen in Settings: `light`, `dark`, or
/// anything else for the system's.
#[tauri::command]
pub fn set_window_theme<R: Runtime>(window: tauri::WebviewWindow<R>, theme: String) -> Res<()> {
    let theme = match theme.as_str() {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    };
    window.set_theme(theme).map_err(|e| e.to_string())
}

/// Opens the newer release's page in the browser.
#[tauri::command]
pub fn open_release_page(state: State<'_, AppState>) -> Res<()> {
    let page = remembered(&state)?.page;
    if !page.starts_with(RELEASES_PAGE) {
        return Err(format!("\"{page}\" is not a UMM release page"));
    }
    open_url(&page)
}

fn remembered(state: &State<'_, AppState>) -> Res<Release> {
    state
        .update
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or_else(|| "no update found; check for updates first".to_string())
}

/// Downloads the newer release's installer, checks it, starts it and closes UMM so that it
/// can replace UMM's files; the installer starts UMM again when it is done. Refused while a
/// game is running with its mods deployed.
#[tauri::command]
pub async fn install_update<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>) -> Res<()> {
    let release = remembered(&state)?;
    let installer = release.installer.clone().ok_or_else(|| {
        "this release has no installer for this system; download it from its page".to_string()
    })?;
    if state.active.lock().map(|a| a.is_some()).unwrap_or(true) {
        return Err("a game is running; update once it has closed".into());
    }
    let emitter = app.clone();
    let path = blocking(&state, move |s| {
        if let Some(game) = s.deployed_game() {
            return Err(umm_core::CoreError::Invalid(format!(
                "{game} still has mods deployed; revert them before updating"
            )));
        }
        s.download_update(&installer, &mut |done, total| {
            let _ = emitter.emit("update-progress", UpdateProgress { done, total });
        })
    })
    .await?;
    let lower = path.to_string_lossy().to_lowercase();
    let started = if lower.ends_with(".msi") {
        std::process::Command::new("msiexec")
            .arg("/i")
            .arg(&path)
            .arg("/passive")
            .spawn()
    } else {
        // NSIS: passive (its progress shown, nothing to click), as an update (shortcuts the
        // user removed stay removed), and starting UMM again once installed.
        std::process::Command::new(&path)
            .args(["/P", "/UPDATE", "/R"])
            .spawn()
    };
    started.map_err(|e| format!("starting the installer: {e}"))?;
    app.exit(0);
    Ok(())
}
