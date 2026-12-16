//! Tauri commands for the mods a mod from Nexus Mods, GameBanana or mod.io needs, as its
//! site lists them.

use crate::commands::{blocking, Res};
use crate::AppState;
use serde::Serialize;
use tauri::State;
use umm_core::DepProblem;

/// A requirement of a mod on in the profile that the profile does not meet.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequirementIssueDto {
    /// The mod needing it.
    pub mod_id: String,
    /// `nexus`, `gamebanana` or `modio`.
    pub site: &'static str,
    /// The mod needed, on that site.
    pub site_mod_id: u64,
    pub name: String,
    pub url: Option<String>,
    /// The installed mod holding it, to turn on or add to the profile.
    pub installed: Option<String>,
    /// `notInstalled`, `notInProfile` or `disabled`.
    pub problem: &'static str,
}

/// The requirements the profile's mods from mod sites list that it does not meet.
#[tauri::command]
pub async fn requirement_issues(
    state: State<'_, AppState>,
    game: String,
    profile: String,
) -> Res<Vec<RequirementIssueDto>> {
    blocking(&state, move |s| {
        Ok(s.requirement_issues(&game, &profile)?
            .into_iter()
            .map(|i| RequirementIssueDto {
                mod_id: i.mod_id,
                site: i.site.as_str(),
                site_mod_id: i.site_mod_id,
                name: i.name,
                url: i.url,
                installed: i.installed,
                problem: match i.problem {
                    DepProblem::NotInstalled => "notInstalled",
                    DepProblem::NotInProfile => "notInProfile",
                    DepProblem::Disabled | DepProblem::TooOld(_) => "disabled",
                },
            })
            .collect())
    })
    .await
}

/// Looks up what the game's mods from mod sites need, for those installed before UMM kept
/// it, a few at a time. How many it filled in; 0 when none were missing.
#[tauri::command]
pub async fn refresh_requirements(state: State<'_, AppState>, game: String) -> Res<usize> {
    blocking(&state, move |s| {
        if !s.requirements_unknown(&game)? {
            return Ok(0);
        }
        s.refresh_requirements(&game)
    })
    .await
}

/// The installed mods whose site lists the mod as needed, to warn before removing it.
#[tauri::command]
pub async fn required_by(
    state: State<'_, AppState>,
    game: String,
    mod_id: String,
) -> Res<Vec<String>> {
    blocking(&state, move |s| s.required_by(&game, &mod_id)).await
}
