//! Changes UMM makes to a game's `game.toml`, done in place so the rest of the file (your
//! comments, layout and other keys) is kept.

use crate::{GameDef, GameDefError};
use std::path::{Path, PathBuf};
use toml_edit::{value, DocumentMut, Item};

fn parse(text: &str, origin: &Path) -> Result<DocumentMut, GameDefError> {
    text.parse::<DocumentMut>().map_err(|e| {
        GameDefError::Unsupported(format!("{} cannot be edited: {e}", origin.display()))
    })
}

/// Sets `[detect] path`, or removes it with `None`.
pub fn set_install_path(
    text: &str,
    origin: &Path,
    path: Option<&Path>,
) -> Result<String, GameDefError> {
    let mut doc = parse(text, origin)?;
    match path {
        Some(p) => {
            let detect = doc
                .entry("detect")
                .or_insert(toml_edit::table())
                .as_table_mut()
                .ok_or_else(|| GameDefError::Unsupported("[detect] is not a table".into()))?;
            detect.insert("path", value(p.display().to_string()));
        }
        None => {
            if let Some(t) = doc.get_mut("detect").and_then(Item::as_table_mut) {
                t.remove("path");
            }
        }
    }
    Ok(doc.to_string())
}

/// Sets `[launch] helpers`, the programs started with the game, or removes it when there are
/// none.
pub fn set_helpers(text: &str, origin: &Path, helpers: &[String]) -> Result<String, GameDefError> {
    let mut doc = parse(text, origin)?;
    let launch = doc
        .get_mut("launch")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| GameDefError::Unsupported("the game has no [launch] section".into()))?;
    if helpers.is_empty() {
        launch.remove("helpers");
    } else {
        let list: toml_edit::Array = helpers.iter().map(String::as_str).collect();
        launch.insert("helpers", value(list));
    }
    Ok(doc.to_string())
}

/// Sets `[nexus] domain`, or removes the section with `None`.
pub fn set_nexus_domain(
    text: &str,
    origin: &Path,
    domain: Option<&str>,
) -> Result<String, GameDefError> {
    let mut doc = parse(text, origin)?;
    match domain {
        Some(d) => {
            if !crate::is_nexus_domain(d) {
                return Err(GameDefError::Unsupported(format!(
                    "\"{d}\" is not a Nexus Mods game name (lower-case letters, digits, - and _)"
                )));
            }
            let t = doc
                .entry("nexus")
                .or_insert(toml_edit::table())
                .as_table_mut()
                .ok_or_else(|| GameDefError::Unsupported("[nexus] is not a table".into()))?;
            t.insert("domain", value(d));
        }
        None => {
            doc.remove("nexus");
        }
    }
    Ok(doc.to_string())
}

/// Sets `[gamebanana] game`, or removes the section with `None`.
pub fn set_gamebanana_game(
    text: &str,
    origin: &Path,
    game: Option<u64>,
) -> Result<String, GameDefError> {
    let mut doc = parse(text, origin)?;
    match game {
        Some(g) => {
            let t = doc
                .entry("gamebanana")
                .or_insert(toml_edit::table())
                .as_table_mut()
                .ok_or_else(|| GameDefError::Unsupported("[gamebanana] is not a table".into()))?;
            t.insert("game", value(g as i64));
        }
        None => {
            doc.remove("gamebanana");
        }
    }
    Ok(doc.to_string())
}

/// Sets `[modio] game`, or removes the section with `None`.
pub fn set_modio_game(
    text: &str,
    origin: &Path,
    game: Option<u64>,
) -> Result<String, GameDefError> {
    let mut doc = parse(text, origin)?;
    match game {
        Some(g) => {
            let t = doc
                .entry("modio")
                .or_insert(toml_edit::table())
                .as_table_mut()
                .ok_or_else(|| GameDefError::Unsupported("[modio] is not a table".into()))?;
            t.insert("game", value(g as i64));
        }
        None => {
            doc.remove("modio");
        }
    }
    Ok(doc.to_string())
}

/// Sets `zip_mods` (the folder each mod goes into as a zip; empty: mods as files), or
/// removes it with `None` (as UMM knows the game).
pub fn set_zip_mods(
    text: &str,
    origin: &Path,
    folder: Option<&str>,
) -> Result<String, GameDefError> {
    let mut doc = parse(text, origin)?;
    match folder {
        Some(f) => {
            doc.insert("zip_mods", value(f.trim()));
        }
        None => {
            doc.remove("zip_mods");
        }
    }
    Ok(doc.to_string())
}

/// The sections a mod loader setup decides.
const SETUP_KEYS: &[&str] = &["loader", "thunderstore", "install", "writable"];

/// Rewrites the sections a mod loader setup decides (`[loader]`, `[thunderstore]`,
/// `[[install]]`, `writable`) to match `def`, leaving everything else as written.
pub fn set_setup(text: &str, origin: &Path, def: &GameDef) -> Result<String, GameDefError> {
    let mut doc = parse(text, origin)?;
    let fresh = toml::to_string(def)
        .map_err(|e| GameDefError::Unsupported(format!("writing the setup: {e}")))?;
    let fresh = parse(&fresh, Path::new("setup"))?;
    for key in SETUP_KEYS {
        match fresh.get(key) {
            Some(item) => {
                doc.insert(key, item.clone());
            }
            None => {
                doc.remove(key);
            }
        }
    }
    Ok(doc.to_string())
}

/// The text of a new `game.toml` for `def`, under a header of comment lines.
pub fn new_file(def: &GameDef, header: &[String]) -> String {
    let mut out = String::new();
    for line in header {
        out.push_str(&format!("# {line}\n"));
    }
    if !header.is_empty() {
        out.push('\n');
    }
    out.push_str(&toml::to_string_pretty(def).expect("game definitions serialize"));
    out
}

/// Where a game's file lives.
pub fn game_file(games_dir: &Path, id: &str) -> PathBuf {
    games_dir.join(id).join(crate::GAME_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LoaderSetup;

    const TEXT: &str = "# My notes about this game\nschema = 1\nname = \"Trip\" # the real name\n\n[detect]\nsteam_app_id = 5\n\n[[install]]\nmatch = \"*.pak\"\ntarget = \"Trip/Content/Paks/~mods/\"\n\n[[install]]\nmatch = \"**\"\ntarget = \"\"\n";

    #[test]
    fn edits_keep_comments_and_other_keys() {
        let p = Path::new("game.toml");
        let t = set_install_path(TEXT, p, Some(Path::new(r"D:\Games\Trip"))).unwrap();
        assert!(t.contains("# My notes about this game"));
        assert!(t.contains("# the real name"));
        let def = GameDef::parse_game(&t, p, "trip").unwrap();
        assert_eq!(
            def.detect.path.as_deref(),
            Some(Path::new(r"D:\Games\Trip"))
        );
        assert_eq!(def.detect.steam_app_id, Some(5));

        let own = def.with_setup(LoaderSetup::Loader, None).unwrap();
        let t2 = set_setup(&t, p, &own).unwrap();
        assert!(t2.contains("# My notes about this game"));
        let back = GameDef::parse_game(&t2, p, "trip").unwrap();
        assert_eq!(back.setup(), Some(LoaderSetup::Loader));
        assert_eq!(back.detect.path, def.detect.path);
        assert_eq!(back.name, "Trip");

        let generic = back.with_setup(LoaderSetup::Generic, None).unwrap();
        let t3 = set_setup(&t2, p, &generic).unwrap();
        let g = GameDef::parse_game(&t3, p, "trip").unwrap();
        assert!(g.loader.is_none());
        assert!(!t3.contains("[loader]"));

        let t4 = set_install_path(&t3, p, None).unwrap();
        assert!(GameDef::parse_game(&t4, p, "trip")
            .unwrap()
            .detect
            .path
            .is_none());
    }

    #[test]
    fn sets_the_nexus_game() {
        let p = Path::new("game.toml");
        let t = set_nexus_domain(TEXT, p, Some("trip")).unwrap();
        assert!(t.contains("# the real name"));
        let def = GameDef::parse_game(&t, p, "trip").unwrap();
        assert_eq!(def.nexus.unwrap().domain, "trip");
        assert!(set_nexus_domain(TEXT, p, Some("Trip Game")).is_err());
        let back = set_nexus_domain(&t, p, None).unwrap();
        assert!(GameDef::parse_game(&back, p, "trip")
            .unwrap()
            .nexus
            .is_none());
        assert!(!back.contains("[nexus]"));

        let bad = format!("{TEXT}\n[nexus]\ndomain = \"../x\"\n");
        assert!(GameDef::parse_game(&bad, p, "trip").is_err());
    }

    #[test]
    fn sets_the_gamebanana_game() {
        let p = Path::new("game.toml");
        let t = set_gamebanana_game(TEXT, p, Some(5506)).unwrap();
        assert!(t.contains("# the real name"));
        let def = GameDef::parse_game(&t, p, "trip").unwrap();
        assert_eq!(def.gamebanana.unwrap().game, 5506);
        let back = set_gamebanana_game(&t, p, None).unwrap();
        assert!(!back.contains("[gamebanana]"));
        assert!(GameDef::parse_game(&back, p, "trip")
            .unwrap()
            .gamebanana
            .is_none());
    }

    #[test]
    fn sets_the_modio_game() {
        let p = Path::new("game.toml");
        let t = set_modio_game(TEXT, p, Some(3289)).unwrap();
        assert!(t.contains("# the real name"));
        let def = GameDef::parse_game(&t, p, "trip").unwrap();
        assert_eq!(def.modio.unwrap().game, 3289);
        let back = set_modio_game(&t, p, None).unwrap();
        assert!(!back.contains("[modio]"));
        assert!(GameDef::parse_game(&back, p, "trip")
            .unwrap()
            .modio
            .is_none());
    }

    #[test]
    fn sets_the_zip_mods_folder() {
        let p = Path::new("game.toml");
        let text = format!("{TEXT}\n[modio]\ngame = 1\n");
        let t = set_zip_mods(&text, p, Some("mods")).unwrap();
        assert!(t.contains("# the real name"));
        let def = GameDef::parse_game(&t, p, "trip").unwrap();
        assert_eq!(def.zip_mods.as_deref(), Some("mods"));
        assert_eq!(def.modio.unwrap().game, 1);
        let off = set_zip_mods(&t, p, Some("")).unwrap();
        let def = GameDef::parse_game(&off, p, "trip").unwrap();
        assert_eq!(def.zip_mods.as_deref(), Some(""));
        let back = set_zip_mods(&off, p, None).unwrap();
        assert!(!back.contains("zip_mods"));
        assert!(GameDef::parse_game(&back, p, "trip")
            .unwrap()
            .zip_mods
            .is_none());
    }

    #[test]
    fn sets_the_programs_started_with_the_game() {
        let p = Path::new("game.toml");
        assert!(set_helpers(TEXT, p, &["C:/Tools/BeatLink.exe".into()]).is_err());
        let text = format!("{TEXT}\n[launch]\nexe = \"Trip.exe\" # the game\n");
        let list = ["C:/Tools/BeatLink.exe".to_string(), "D:/Trainer.exe".into()];
        let t = set_helpers(&text, p, &list).unwrap();
        assert!(t.contains("# the game"));
        let def = GameDef::parse_game(&t, p, "trip").unwrap();
        assert_eq!(def.launch.unwrap().helpers, list);
        let back = set_helpers(&t, p, &[]).unwrap();
        assert!(!back.contains("helpers"));
        let def = GameDef::parse_game(&back, p, "trip").unwrap();
        assert!(def.launch.unwrap().helpers.is_empty());
    }

    #[test]
    fn the_folder_is_the_id() {
        let p = Path::new("game.toml");
        let def = GameDef::parse_game(TEXT, p, "trip").unwrap();
        assert_eq!(def.id, "trip");
        assert!(!new_file(&def, &[]).lines().any(|l| l.starts_with("id =")));
    }
}
