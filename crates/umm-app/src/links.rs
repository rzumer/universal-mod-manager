//! Tauri commands for mod sites' install links: UMM as their handler, and the link UMM
//! was started with.

use crate::commands::{blocking, Res};
use crate::dto::*;
use crate::AppState;
use std::path::PathBuf;
use tauri::State;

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
