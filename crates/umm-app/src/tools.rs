//! Tauri commands for third-party programs UMM downloads when the user asks (WeiDU, me3,
//! Frosty Mod Manager).

use crate::commands::{blocking, Res};
use crate::AppState;
use serde::Serialize;
use tauri::State;
use umm_core::{Tool, ToolOffer};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolOfferDto {
    pub name: String,
    pub version: String,
    /// Bytes.
    pub size: u64,
    pub licence: String,
    /// The project's page.
    pub source: String,
    pub installed: bool,
}

impl From<ToolOffer> for ToolOfferDto {
    fn from(o: ToolOffer) -> Self {
        ToolOfferDto {
            name: o.name,
            version: o.version,
            size: o.size,
            licence: o.licence,
            source: o.source,
            installed: o.installed,
        }
    }
}

/// A tool, for the buttons that get it: its releases page, and whether UMM can download it or
/// take a copy of the user's.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ToolDto {
    pub id: &'static str,
    pub name: &'static str,
    pub page: String,
    pub download: bool,
    pub choose: bool,
}

impl From<Tool> for ToolDto {
    fn from(t: Tool) -> Self {
        ToolDto {
            id: t.id(),
            name: t.name(),
            page: t.releases_page(),
            download: t.downloadable(),
            choose: t.choosable(),
        }
    }
}

fn tool(id: &str) -> Result<Tool, umm_core::CoreError> {
    Tool::from_id(id).ok_or_else(|| umm_core::CoreError::Invalid(format!("no tool \"{id}\"")))
}

/// What downloading a tool means (`null` when it has no build for this system).
#[tauri::command]
pub async fn tool_offer(state: State<'_, AppState>, id: String) -> Res<Option<ToolOfferDto>> {
    blocking(&state, move |s| {
        Ok(s.tool_offer(tool(&id)?).map(Into::into))
    })
    .await
}

/// Downloads a tool, checked against its pinned checksum, at the user's request.
#[tauri::command]
pub async fn download_tool(state: State<'_, AppState>, id: String) -> Res<()> {
    blocking(&state, move |s| {
        s.download_tool(tool(&id)?, &mut |_| {})?;
        Ok(())
    })
    .await
}

/// Points UMM at the user's own copy of a tool (WeiDU, Frosty Mod Manager).
#[tauri::command]
pub async fn set_tool_exe(state: State<'_, AppState>, id: String, path: String) -> Res<()> {
    blocking(&state, move |s| {
        s.set_tool_exe(tool(&id)?, std::path::Path::new(&path))
    })
    .await
}
