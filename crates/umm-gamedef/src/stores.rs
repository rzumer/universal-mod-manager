//! Games installed through GOG Galaxy and the Epic Games Launcher, as each records them:
//! GOG in the registry (`GOG.com\Games\<id>`), Epic in a manifest per game
//! (`%PROGRAMDATA%\Epic\EpicGamesLauncher\Data\Manifests\*.item`). Both are on Windows only.

use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The store a game was installed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    Gog,
    Epic,
}

impl Store {
    pub fn label(self) -> &'static str {
        match self {
            Store::Gog => "GOG",
            Store::Epic => "Epic Games",
        }
    }
}

/// A game a store has installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreGame {
    pub store: Store,
    /// The store's id for it (GOG's game id, Epic's app name).
    pub id: String,
    pub name: String,
    /// Its folder.
    pub path: PathBuf,
    /// Its exe, relative to its folder (`/`-separated), when the store says.
    pub exe: Option<String>,
}

/// Every game GOG Galaxy and the Epic Games Launcher have installed, by name.
pub fn installed() -> Vec<StoreGame> {
    let mut games = gog();
    games.extend(epic());
    games.sort_by_key(|g| g.name.to_lowercase());
    games
}

/// `exe` relative to `folder`, when it is in it. (GOG Galaxy's records are only read on
/// Windows; the tests use it everywhere.)
#[cfg_attr(not(windows), allow(dead_code))]
fn relative(folder: &Path, exe: &Path) -> Option<String> {
    let rel = exe.strip_prefix(folder).ok()?;
    let s = rel.to_string_lossy().replace('\\', "/");
    (!s.is_empty()).then_some(s)
}

#[cfg(windows)]
fn gog() -> Vec<StoreGame> {
    use crate::registry::{read_string, subkeys, Hive};
    const KEY: &str = r"SOFTWARE\WOW6432Node\GOG.com\Games";
    subkeys(Hive::LocalMachine, KEY)
        .into_iter()
        .filter_map(|id| {
            let key = format!(r"{KEY}\{id}");
            let get = |v: &str| read_string(Hive::LocalMachine, &key, v).filter(|s| !s.is_empty());
            let path = PathBuf::from(get("path")?);
            if !path.is_dir() {
                return None;
            }
            // DLCs have a key of their own, pointing at their game's.
            if get("dependsOn").is_some() {
                return None;
            }
            let exe = get("exe").and_then(|e| relative(&path, Path::new(&e)));
            Some(StoreGame {
                store: Store::Gog,
                name: get("gameName").unwrap_or_else(|| id.clone()),
                id,
                path,
                exe,
            })
        })
        .collect()
}

#[cfg(not(windows))]
fn gog() -> Vec<StoreGame> {
    Vec::new()
}

fn epic() -> Vec<StoreGame> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let Some(data) = std::env::var_os("PROGRAMDATA") else {
        return Vec::new();
    };
    epic_in(&PathBuf::from(data).join(r"Epic\EpicGamesLauncher\Data\Manifests"))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EpicManifest {
    display_name: String,
    install_location: String,
    #[serde(default)]
    launch_executable: String,
    app_name: String,
    #[serde(default)]
    main_game_app_name: Option<String>,
    #[serde(default, rename = "bIsIncompleteInstall")]
    incomplete: bool,
}

/// The games whose manifests are in `dir`: complete installs of games, not their DLCs.
pub fn epic_in(dir: &Path) -> Vec<StoreGame> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("item"))
        })
        .filter_map(|e| {
            let text = std::fs::read(e.path()).ok()?;
            let m: EpicManifest = serde_json::from_slice(&text).ok()?;
            let dlc = m
                .main_game_app_name
                .as_deref()
                .is_some_and(|main| !main.is_empty() && main != m.app_name);
            let path = PathBuf::from(&m.install_location);
            if m.incomplete || dlc || !path.is_dir() {
                return None;
            }
            let exe = Some(m.launch_executable.replace('\\', "/")).filter(|e| !e.is_empty());
            Some(StoreGame {
                store: Store::Epic,
                id: m.app_name,
                name: m.display_name,
                path,
                exe,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epic_manifests_list_installed_games_but_not_dlcs() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("Games/Witcher3");
        std::fs::create_dir_all(&game).unwrap();
        let manifests = tmp.path().join("Manifests");
        std::fs::create_dir_all(&manifests).unwrap();
        let item = |name: &str, body: serde_json::Value| {
            std::fs::write(manifests.join(name), body.to_string()).unwrap()
        };
        let loc = game.display().to_string();
        item(
            "a.item",
            serde_json::json!({
                "DisplayName": "The Witcher 3", "InstallLocation": loc,
                "LaunchExecutable": "bin\\x64\\witcher3.exe", "AppName": "Wolf", "MainGameAppName": "Wolf"
            }),
        );
        item(
            "b.item",
            serde_json::json!({
                "DisplayName": "Blood and Wine", "InstallLocation": loc,
                "LaunchExecutable": "", "AppName": "WolfDlc", "MainGameAppName": "Wolf"
            }),
        );
        item(
            "c.item",
            serde_json::json!({
                "DisplayName": "Half done", "InstallLocation": loc, "AppName": "Half",
                "bIsIncompleteInstall": true
            }),
        );
        item(
            "d.item",
            serde_json::json!({
                "DisplayName": "Uninstalled", "InstallLocation": tmp.path().join("gone").display().to_string(),
                "AppName": "Gone"
            }),
        );
        std::fs::write(manifests.join("notes.txt"), "x").unwrap();
        let games = epic_in(&manifests);
        assert_eq!(games.len(), 1, "{games:?}");
        assert_eq!(games[0].name, "The Witcher 3");
        assert_eq!(games[0].exe.as_deref(), Some("bin/x64/witcher3.exe"));
        assert_eq!(games[0].store, Store::Epic);
    }

    #[test]
    fn an_exe_is_named_relative_to_its_folder() {
        assert_eq!(
            relative(Path::new("C:/G"), Path::new("C:/G/bin/game.exe")).as_deref(),
            Some("bin/game.exe")
        );
        assert_eq!(relative(Path::new("C:/G"), Path::new("D:/x.exe")), None);
    }
}
