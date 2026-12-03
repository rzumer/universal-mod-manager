//! Frosty mods (`.fbmod`), for Frostbite games (Mirror's Edge Catalyst, Battlefield, Star Wars
//! Battlefront, Need for Speed, Dragon Age: Inquisition...). They cannot be placed in the game
//! folder: Frosty Mod Manager (github.com/CadeEvs/FrostyToolsuite) builds the game's data with
//! them in `ModData/<pack>` and starts the game on it. So UMM drives it: at launch it copies
//! the profile's Frosty mods, in its order, into Frosty's mods folder for the game, writes them
//! as a pack in Frosty's settings, and runs `FrostyModManager.exe -launch <pack>`, which
//! applies them, starts the game and closes. Nothing is asked of the user first: UMM downloads
//! Frosty the first time it is needed, and sets the game up in Frosty's settings as Frosty's
//! own first run would (the game's name and folder).
//!
//! Frosty applies a pack's mods in order, a later one's change to a resource replacing an
//! earlier one's: the profile's order, where a mod lower in the list wins.

use crate::tools::{Asset, Pinned};
use crate::{CoreError, Result, Session};
use serde_json::{Map, Value};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use umm_gamedef::GameDef;
use umm_store::fsutil::{write_atomic, IoCtx};
use umm_store::Profile;

/// Frosty Mod Manager's program.
pub const FROSTY_EXE: &str = "FrostyModManager.exe";

/// What a Frosty mod starts with: "FROSTY", 0, 1 (its magic, a little-endian u64).
const FBMOD_MAGIC: &[u8; 8] = b"FROSTY\x00\x01";

/// The name UMM's copies of mods take in Frosty's mods folder: `UMM.<mod>.<file>`.
const COPY_PREFIX: &str = "UMM.";

pub use umm_deploy::is_fbmod;

/// What a Frosty mod's header says: the game it is for, as Frosty names it
/// (`MirrorsEdgeCatalyst`), and that game's version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FbmodHeader {
    pub profile: String,
    pub game_version: i32,
}

/// Reads a Frosty mod's header: magic, format version (u32), data offset (i64), data count
/// (i32), the game's name (a length byte, then the name), the game's version (i32). `None`
/// for a file that is not one (an older mod in Frosty's earlier format among them).
pub fn read_fbmod(path: &Path) -> Option<FbmodHeader> {
    let mut f = fs::File::open(path).ok()?;
    let mut head = [0u8; 8 + 4 + 8 + 4 + 1];
    f.read_exact(&mut head).ok()?;
    if &head[..8] != FBMOD_MAGIC {
        return None;
    }
    let mut name = vec![0u8; head[24] as usize];
    f.read_exact(&mut name).ok()?;
    let mut version = [0u8; 4];
    f.read_exact(&mut version).ok()?;
    Some(FbmodHeader {
        profile: String::from_utf8(name).ok()?,
        game_version: i32::from_le_bytes(version),
    })
}

/// A Frosty mod of a profile's, with its companion `<name>_NN.archive` files (older mods').
#[derive(Debug, Clone)]
pub(crate) struct FrostyMod {
    pub owner: String,
    /// Its file name in Frosty's mods folder: `UMM.<mod>.<file>`.
    pub name: String,
    pub source: PathBuf,
    pub archives: Vec<(String, PathBuf)>,
}

/// The game's name as Frosty knows it: its exe's name without `.exe`.
pub(crate) fn frosty_profile(def: &GameDef) -> Option<String> {
    let exe = &def.launch.as_ref()?.exe;
    let file = exe.rsplit(['/', '\\']).next()?;
    let stem = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))?;
    Some(stem.to_string())
}

/// Frosty Mod Manager's settings file: `%LOCALAPPDATA%\Frosty\manager_config.json`.
fn frosty_config() -> Option<PathBuf> {
    Some(
        dirs::data_local_dir()?
            .join("Frosty")
            .join("manager_config.json"),
    )
}

/// What UMM changed in Frosty's settings for a launch, put back afterwards: its own choice of
/// a game to open on, and the game's folder when Frosty knew another copy of it.
#[derive(Debug, Clone)]
pub(crate) struct FrostyRestore {
    config: PathBuf,
    use_default: Option<Value>,
    default_profile: Option<Value>,
    /// The game's key in Frosty's settings, and the folder Frosty had for it.
    game_path: Option<(String, Value)>,
}

/// A game's entry in Frosty's settings, as Frosty's first run writes it.
fn game_entry(game_dir: &Path) -> Value {
    serde_json::json!({
        "GamePath": game_dir.display().to_string(),
        "BookmarkDb": "[Asset Bookmarks]|[Legacy Bookmarks]",
        "Options": {},
        "Packs": {},
    })
}

/// How a launch runs through Frosty Mod Manager.
#[derive(Debug, Clone)]
pub(crate) struct FrostyLaunch {
    pub exe: PathBuf,
    pub pack: String,
    pub restore: FrostyRestore,
}

/// Puts `names` (in order) in `config`'s pack for `game`, whose exe is in `game_dir`, and
/// makes Frosty open on that game, which its `-launch` needs. Sets the game up first when
/// Frosty does not know it (its settings are created when it has none), and points it at
/// `game_dir`. Returns what it changed, to put back.
fn write_pack(
    config_path: &Path,
    game: &str,
    game_dir: &Path,
    pack: &str,
    names: &[String],
) -> Result<FrostyRestore> {
    let mut config: Value = match fs::read_to_string(config_path) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| CoreError::Invalid(format!("reading {}: {e}", config_path.display())))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            serde_json::json!({ "Games": {}, "GlobalOptions": {} })
        }
        Err(e) => {
            return Err(CoreError::Invalid(format!(
                "reading {}: {e}",
                config_path.display()
            )))
        }
    };
    let invalid = || CoreError::Invalid(format!("{} is not as expected", config_path.display()));
    let root = config.as_object_mut().ok_or_else(invalid)?;
    let games = root
        .entry("Games")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(invalid)?;
    let key = match games.keys().find(|k| k.eq_ignore_ascii_case(game)) {
        Some(k) => k.clone(),
        None => {
            games.insert(game.to_string(), game_entry(game_dir));
            game.to_string()
        }
    };
    let entry = games
        .get_mut(&key)
        .and_then(Value::as_object_mut)
        .ok_or_else(invalid)?;
    // Frosty applies the mods to the copy of the game it knows: this one, for this launch.
    let here = Value::String(game_dir.display().to_string());
    let game_path = match entry.insert("GamePath".into(), here.clone()) {
        Some(old) if old != here => Some((key.clone(), old)),
        _ => None,
    };
    let packs = entry
        .entry("Packs")
        .or_insert_with(|| Value::Object(Map::new()));
    let packs = packs.as_object_mut().ok_or_else(invalid)?;
    let list: Vec<String> = names.iter().map(|n| format!("{n}:True")).collect();
    packs.insert(pack.to_string(), Value::String(list.join("|")));
    let global = root
        .entry("GlobalOptions")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(invalid)?;
    let restore = FrostyRestore {
        config: config_path.to_path_buf(),
        use_default: global.insert("UseDefaultProfile".into(), Value::Bool(true)),
        default_profile: global.insert("DefaultProfile".into(), Value::String(key)),
        game_path,
    };
    if let Some(dir) = config_path.parent() {
        fs::create_dir_all(dir).ctx(|| format!("creating {}", dir.display()))?;
    }
    let text =
        serde_json::to_string_pretty(&config).map_err(|e| CoreError::Invalid(e.to_string()))?;
    write_atomic(config_path, text.as_bytes())
        .ctx(|| format!("writing {}", config_path.display()))?;
    Ok(restore)
}

impl FrostyRestore {
    /// Puts back Frosty's own choice of a game to open on, which Frosty saved again as it
    /// closed, and the game's folder it had. Best effort: Frosty works either way.
    pub(crate) fn put_back(&self) {
        let Ok(text) = fs::read_to_string(&self.config) else {
            return;
        };
        let Ok(mut config) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
        else {
            return;
        };
        if let Some((key, old)) = &self.game_path {
            if let Some(entry) = config
                .get_mut("Games")
                .and_then(|g| g.get_mut(key))
                .and_then(Value::as_object_mut)
            {
                entry.insert("GamePath".into(), old.clone());
            }
        }
        let Some(global) = config
            .get_mut("GlobalOptions")
            .and_then(Value::as_object_mut)
        else {
            return;
        };
        for (key, old) in [
            ("UseDefaultProfile", &self.use_default),
            ("DefaultProfile", &self.default_profile),
        ] {
            match old {
                Some(v) => global.insert(key.into(), v.clone()),
                None => global.remove(key),
            };
        }
        if let Ok(text) = serde_json::to_string_pretty(&config) {
            let _ = write_atomic(&self.config, text.as_bytes());
        }
    }
}

/// Frosty's mods folder for a game: `<custom folder>/<game>` when its settings name one that
/// exists, else `Mods/<game>` beside its program.
fn mods_dir(exe: &Path, config: &Path, game: &str) -> PathBuf {
    let custom = fs::read_to_string(config)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok())
        .and_then(|c| {
            c.get("GlobalOptions")?
                .get("CustomModsDirectory")?
                .as_str()
                .map(PathBuf::from)
        })
        .filter(|p| p.is_dir());
    match custom {
        Some(dir) => dir.join(game),
        None => exe
            .parent()
            .unwrap_or(Path::new("."))
            .join("Mods")
            .join(game),
    }
}

/// Copies the mods into `dir` (a file already there with the same size is kept), and removes
/// UMM's copies no longer wanted.
fn sync_mods(dir: &Path, mods: &[FrostyMod]) -> Result<()> {
    fs::create_dir_all(dir).ctx(|| format!("creating {}", dir.display()))?;
    let mut wanted: Vec<String> = Vec::new();
    for m in mods {
        for (name, source) in
            std::iter::once((&m.name, &m.source)).chain(m.archives.iter().map(|(n, s)| (n, s)))
        {
            let dest = dir.join(name);
            let same = match (fs::metadata(&dest), fs::metadata(source)) {
                (Ok(a), Ok(b)) => a.len() == b.len(),
                _ => false,
            };
            if !same {
                fs::copy(source, &dest).ctx(|| format!("copying {}", source.display()))?;
            }
            wanted.push(name.to_lowercase());
        }
    }
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with(COPY_PREFIX) && !wanted.contains(&name.to_lowercase()) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    Ok(())
}

/// The release UMM downloads the first time a launch needs it, or when asked
/// (github.com/CadeEvs/FrostyToolsuite, CC BY-NC-ND 4.0).
/// GitHub gives no checksum for it: this one was taken from the download. The copy UMM keeps
/// has a mods folder of its own, next to its exe; its settings are Frosty's usual ones.
pub(crate) const FROSTY: Pinned = Pinned {
    id: "frosty",
    name: "Frosty Mod Manager",
    repo: "CadeEvs/FrostyToolsuite",
    release: "v1.0.6.3",
    version: "1.0.6.3",
    licence: "CC BY-NC-ND 4.0",
    asset: if cfg!(windows) {
        Some(Asset {
            file: "FrostyModManager.zip",
            sha256: "c7cf94239bcfeb9203330debe7c68c8a02c07bb24df44dde8d69ace934c69b19",
            size: 83_316_582,
        })
    } else {
        None
    },
    exe: FROSTY_EXE,
};

/// The file that keeps where Frosty Mod Manager is.
fn frosty_tool(data_root: &Path) -> PathBuf {
    data_root.join("tools").join("frosty.txt")
}

impl Session {
    /// Where Frosty Mod Manager is: the one the user chose, else the one UMM downloaded.
    pub fn frosty_exe(&self) -> Option<PathBuf> {
        fs::read_to_string(frosty_tool(self.data.root()))
            .ok()
            .map(|text| PathBuf::from(text.trim()))
            .filter(|path| path.is_file())
            .or_else(|| FROSTY.installed(self.data.root()))
    }

    /// Opens Frosty Mod Manager, for its own settings.
    pub fn open_frosty(&self) -> Result<()> {
        let exe = self.frosty_exe().ok_or_else(|| {
            CoreError::Invalid("Frosty Mod Manager is not chosen or downloaded".into())
        })?;
        let mut cmd = std::process::Command::new(&exe);
        if let Some(dir) = exe.parent() {
            cmd.current_dir(dir);
        }
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| CoreError::Invalid(format!("could not open Frosty Mod Manager: {e}")))?;
        Ok(())
    }

    /// Keeps where Frosty Mod Manager (`FrostyModManager.exe`) is, for Frosty mods.
    pub fn set_frosty_exe(&self, path: &Path) -> Result<()> {
        let ok = path.is_file()
            && path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(FROSTY_EXE));
        if !ok {
            return Err(CoreError::Invalid(format!(
                "{} is not Frosty Mod Manager's {FROSTY_EXE}",
                path.display()
            )));
        }
        let file = frosty_tool(self.data.root());
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir).ctx(|| format!("creating {}", dir.display()))?;
        }
        write_atomic(&file, path.display().to_string().as_bytes())
            .ctx(|| format!("writing {}", file.display()))?;
        Ok(())
    }

    /// Whether one of the game's mods is a Frosty mod.
    pub fn has_frosty_mods(&self, id: &str) -> Result<bool> {
        Ok(umm_store::list_mods(&self.data.game(id))?
            .iter()
            .any(|m| m.files.keys().any(|f| is_fbmod(f))))
    }

    /// The profile's Frosty mods, in its order.
    pub(crate) fn frosty_mods(&self, id: &str, profile: &Profile) -> Vec<FrostyMod> {
        let game = self.data.game(id);
        let mut out = Vec::new();
        for mid in profile.enabled_ids() {
            let Ok(meta) = umm_store::load_mod(&game, mid) else {
                continue;
            };
            let root = game.mod_files_dir(&meta.id);
            let files: Vec<&String> = meta.files.keys().collect();
            for f in files.iter().filter(|f| is_fbmod(f)) {
                let file = f.rsplit('/').next().unwrap_or(f);
                let stem = &file[..file.len() - ".fbmod".len()];
                let dir = &f[..f.len() - file.len()];
                let copy_stem = format!("{COPY_PREFIX}{}.{stem}", meta.id);
                // Older mods' resources beside them: `<name>_01.archive`, ...
                let archives = files
                    .iter()
                    .filter_map(|o| {
                        let rest = o.strip_prefix(dir)?;
                        let lower = rest.to_ascii_lowercase();
                        let n = lower
                            .strip_prefix(&format!("{}_", stem.to_ascii_lowercase()))?
                            .strip_suffix(".archive")?;
                        (!n.is_empty()
                            && n.chars().all(|c| c.is_ascii_digit())
                            && !rest.contains('/'))
                        .then(|| (format!("{copy_stem}_{n}.archive"), root.join(o.as_str())))
                    })
                    .collect();
                out.push(FrostyMod {
                    owner: meta.id.clone(),
                    name: format!("{copy_stem}.fbmod"),
                    source: root.join(f.as_str()),
                    archives,
                });
            }
        }
        out
    }

    /// Gets a launch through Frosty Mod Manager ready, when the profile has Frosty mods: they
    /// are checked against the game, Frosty is downloaded when there is none yet, and the mods
    /// are copied to its mods folder and written as a pack (`UMM <profile>`) in its settings.
    pub(crate) fn prepare_frosty(
        &self,
        def: &GameDef,
        profile: &Profile,
        progress: &mut dyn FnMut(&str),
    ) -> Result<Option<FrostyLaunch>> {
        let mods = self.frosty_mods(&def.id, profile);
        if mods.is_empty() {
            return Ok(None);
        }
        let config = frosty_config().ok_or_else(|| {
            CoreError::Invalid("Frosty Mod Manager's settings were not found".into())
        })?;
        self.prepare_frosty_with(def, profile, mods, &config, progress)
            .map(Some)
    }

    fn prepare_frosty_with(
        &self,
        def: &GameDef,
        profile: &Profile,
        mods: Vec<FrostyMod>,
        config: &Path,
        progress: &mut dyn FnMut(&str),
    ) -> Result<FrostyLaunch> {
        let game = frosty_profile(def)
            .ok_or_else(|| CoreError::Invalid("the game has no exe to start".into()))?;
        // The folder holding the game's exe, which Frosty calls the game's path.
        let exe_rel = &def.launch.as_ref().expect("has an exe").exe;
        let game_dir = self
            .install_path(def)?
            .map(|(root, _)| root.join(exe_rel))
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .ok_or_else(|| CoreError::Invalid("the game's folder is not known".into()))?;
        for m in &mods {
            let file = m.source.file_name().unwrap_or_default().to_string_lossy();
            match read_fbmod(&m.source) {
                Some(h) if h.profile.eq_ignore_ascii_case(&game) => {}
                Some(h) => {
                    return Err(CoreError::Invalid(format!(
                        "{file} (mod `{}`) is a Frosty mod for {}, not this game",
                        m.owner, h.profile
                    )))
                }
                None => {
                    return Err(CoreError::Invalid(format!(
                        "{file} (mod `{}`) is not a Frosty mod UMM can read: it may be in Frosty's \
                         older format, which Frosty Mod Manager converts when you install it there",
                        m.owner
                    )))
                }
            }
        }
        let exe = match self.frosty_exe() {
            Some(exe) => exe,
            None => self.pinned_tool(&FROSTY, progress).map_err(|e| {
                CoreError::Invalid(format!(
                    "Frosty mods are applied by Frosty Mod Manager, which UMM could not get: {e}. \
                     You can choose a copy you have in the Actions tab"
                ))
            })?,
        };
        if umm_launch::is_any_running(&[FROSTY_EXE.to_string()]).unwrap_or(false) {
            return Err(CoreError::Invalid(
                "Frosty Mod Manager is open: close it first, as it saves its settings over UMM's \
                 when it closes"
                    .into(),
            ));
        }
        sync_mods(&mods_dir(&exe, config, &game), &mods)?;
        let pack = format!("UMM {}", profile.name);
        let names: Vec<String> = mods.iter().map(|m| m.name.clone()).collect();
        let restore = write_pack(config, &game, &game_dir, &pack, &names)?;
        Ok(FrostyLaunch { exe, pack, restore })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fbmod(profile: &str, version: i32) -> Vec<u8> {
        let mut b = FBMOD_MAGIC.to_vec();
        b.extend(5u32.to_le_bytes());
        b.extend(0i64.to_le_bytes());
        b.extend(0i32.to_le_bytes());
        b.push(profile.len() as u8);
        b.extend(profile.as_bytes());
        b.extend(version.to_le_bytes());
        b.extend(b"Title\0");
        b
    }

    #[test]
    fn reads_a_frosty_mods_header() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("a.fbmod");
        fs::write(&p, fbmod("MirrorsEdgeCatalyst", 20160607)).unwrap();
        assert_eq!(
            read_fbmod(&p),
            Some(FbmodHeader {
                profile: "MirrorsEdgeCatalyst".into(),
                game_version: 20160607
            })
        );
        fs::write(&p, b"FBMODV3 not this").unwrap();
        assert_eq!(read_fbmod(&p), None);
    }

    #[test]
    fn writes_the_pack_and_puts_frostys_choice_back() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("manager_config.json");
        let before = r#"{"Games":{"MirrorsEdgeCatalyst":{"GamePath":"D:\\MEC","Options":{"SelectedPack":"Mine"},"Packs":{"Mine":"other.fbmod:True"}}},"GlobalOptions":{"UseDefaultProfile":false}}"#;
        fs::write(&config, before).unwrap();
        let names = ["UMM.a.One.fbmod".to_string(), "UMM.b.Two.fbmod".into()];
        let restore = write_pack(
            &config,
            "mirrorsedgecatalyst",
            Path::new("D:\\MEC"),
            "UMM Default",
            &names,
        )
        .unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        let packs = &v["Games"]["MirrorsEdgeCatalyst"]["Packs"];
        assert_eq!(
            packs["UMM Default"],
            "UMM.a.One.fbmod:True|UMM.b.Two.fbmod:True"
        );
        assert_eq!(packs["Mine"], "other.fbmod:True");
        assert_eq!(v["Games"]["MirrorsEdgeCatalyst"]["GamePath"], "D:\\MEC");
        assert_eq!(v["GlobalOptions"]["UseDefaultProfile"], true);
        assert_eq!(v["GlobalOptions"]["DefaultProfile"], "MirrorsEdgeCatalyst");

        restore.put_back();
        let v: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(v["GlobalOptions"]["UseDefaultProfile"], false);
        assert!(v["GlobalOptions"].get("DefaultProfile").is_none());
        // The pack stays, for Frosty's own window.
        assert!(v["Games"]["MirrorsEdgeCatalyst"]["Packs"]["UMM Default"].is_string());

        // A game Frosty has not been set up for is, as its first run would.
        let bf1 = Path::new("E:\\Games\\Battlefield 1");
        write_pack(&config, "bf1", bf1, "UMM Default", &names).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        let entry = &v["Games"]["bf1"];
        assert_eq!(entry["GamePath"], "E:\\Games\\Battlefield 1");
        assert_eq!(entry["BookmarkDb"], "[Asset Bookmarks]|[Legacy Bookmarks]");
        assert!(entry["Options"].is_object());
        assert_eq!(
            entry["Packs"]["UMM Default"],
            "UMM.a.One.fbmod:True|UMM.b.Two.fbmod:True"
        );
        assert!(v["Games"]["MirrorsEdgeCatalyst"].is_object());
    }

    #[test]
    fn sets_frosty_up_without_its_first_run() {
        let tmp = tempfile::tempdir().unwrap();
        // No settings at all: Frosty has never run.
        let config = tmp.path().join("Frosty").join("manager_config.json");
        let names = ["UMM.a.One.fbmod".to_string()];
        let game = tmp.path().join("MEC");
        let restore =
            write_pack(&config, "MirrorsEdgeCatalyst", &game, "UMM Default", &names).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(
            v["Games"]["MirrorsEdgeCatalyst"]["GamePath"],
            game.display().to_string()
        );
        assert_eq!(v["GlobalOptions"]["DefaultProfile"], "MirrorsEdgeCatalyst");
        restore.put_back();
        let v: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        assert!(v["GlobalOptions"].get("UseDefaultProfile").is_none());
        // The game stays set up, as Frosty's first run leaves it.
        assert_eq!(
            v["Games"]["MirrorsEdgeCatalyst"]["GamePath"],
            game.display().to_string()
        );

        // Frosty knew another copy of the game: this launch's is used, and the other put back.
        let other = r#"{"Games":{"MirrorsEdgeCatalyst":{"GamePath":"D:\\Other","Packs":{}}},"GlobalOptions":{}}"#;
        fs::write(&config, other).unwrap();
        let restore =
            write_pack(&config, "MirrorsEdgeCatalyst", &game, "UMM Default", &names).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(
            v["Games"]["MirrorsEdgeCatalyst"]["GamePath"],
            game.display().to_string()
        );
        restore.put_back();
        let v: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(v["Games"]["MirrorsEdgeCatalyst"]["GamePath"], "D:\\Other");
    }

    #[test]
    fn a_profiles_frosty_mods_go_to_frosty_in_its_order() {
        use crate::{ImportOptions, DEFAULT_PROFILE};
        const GAME: &str = "mec";
        let tmp = tempfile::tempdir().unwrap();
        // No answers: Frosty's download fails, as offline.
        let http = std::sync::Arc::new(umm_sources::net::FakeHttp::default());
        let s = Session::open_with(Some(tmp.path().join("data")), http.clone()).unwrap();
        let root = tmp.path().join("game");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("MirrorsEdgeCatalyst.exe"), b"MZ").unwrap();
        let def_path = s.data.game(GAME).def_path();
        fs::create_dir_all(def_path.parent().unwrap()).unwrap();
        fs::write(
            &def_path,
            "schema = 1\nname = \"MEC\"\n[detect]\nmarker = \"MirrorsEdgeCatalyst.exe\"\n\
             [launch]\nexe = \"MirrorsEdgeCatalyst.exe\"\n\
             [[install]]\nmatch = \"**\"\ntarget = \"\"\n",
        )
        .unwrap();
        s.set_install_path(GAME, &root).unwrap();
        for (name, game) in [
            ("first", "MirrorsEdgeCatalyst"),
            ("second", "MirrorsEdgeCatalyst"),
        ] {
            let dir = tmp.path().join(name);
            fs::create_dir_all(dir.join("Frosty")).unwrap();
            fs::write(dir.join("Frosty").join("Run.fbmod"), fbmod(game, 1)).unwrap();
            fs::write(dir.join("Frosty").join("Run_01.archive"), b"res").unwrap();
            fs::write(dir.join("readme.txt"), name).unwrap();
            s.import(GAME, &dir, ImportOptions::default(), DEFAULT_PROFILE)
                .unwrap();
        }
        assert!(s.has_frosty_mods(GAME).unwrap());

        // Their Frosty files stay out of the game folder; the rest is placed as usual.
        let plan = s.plan(GAME, DEFAULT_PROFILE).unwrap();
        let skipped: Vec<&str> = plan
            .skipped
            .iter()
            .filter(|k| k.reason == umm_deploy::FROSTY_REASON)
            .map(|k| k.file.as_str())
            .collect();
        assert_eq!(skipped.len(), 4, "{skipped:?}");
        assert!(plan.files.iter().any(|f| f.target.as_str() == "readme.txt"));

        // None yet: the launch downloads it, and says what went wrong when it cannot.
        let def = s.def(GAME).unwrap().def;
        let profile = umm_store::load_profile(&s.data.game(GAME), DEFAULT_PROFILE).unwrap();
        let mods = s.frosty_mods(GAME, &profile);
        let config = tmp.path().join("Frosty").join("manager_config.json");
        let mut said = Vec::new();
        let err = s
            .prepare_frosty_with(&def, &profile, mods.clone(), &config, &mut |m| {
                said.push(m.to_string())
            })
            .unwrap_err();
        if cfg!(windows) {
            assert!(err.to_string().contains("could not get"), "{err}");
            assert!(
                said.iter().any(|m| m.contains("Downloading Frosty")),
                "{said:?}"
            );
            let asked = http.requests.lock().unwrap().clone();
            assert!(
                asked.iter().any(|u| u.contains("FrostyModManager.zip")),
                "{asked:?}"
            );
        }
        // Nothing was set up in Frosty's settings.
        assert!(!config.exists());

        // The copy UMM downloaded serves, until the user chooses another.
        let downloaded = s
            .data
            .root()
            .join("tools/frosty/1.0.6.3/FrostyModManager")
            .join(FROSTY_EXE);
        fs::create_dir_all(downloaded.parent().unwrap()).unwrap();
        fs::write(&downloaded, b"MZ").unwrap();
        assert_eq!(s.frosty_exe(), Some(downloaded.clone()));

        let frosty = tmp.path().join("FrostyToolsuite");
        fs::create_dir_all(&frosty).unwrap();
        fs::write(frosty.join(FROSTY_EXE), b"MZ").unwrap();
        assert!(s.set_frosty_exe(&frosty.join("Other.exe")).is_err());
        s.set_frosty_exe(&frosty.join(FROSTY_EXE)).unwrap();
        assert_eq!(s.frosty_exe(), Some(frosty.join(FROSTY_EXE)));
        fs::create_dir_all(config.parent().unwrap()).unwrap();
        fs::write(
            &config,
            r#"{"Games":{"MirrorsEdgeCatalyst":{"Packs":{}}},"GlobalOptions":{}}"#,
        )
        .unwrap();
        let f = s
            .prepare_frosty_with(&def, &profile, mods, &config, &mut |_| {})
            .unwrap();
        assert_eq!(f.pack, "UMM Default");
        let v: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(
            v["Games"]["MirrorsEdgeCatalyst"]["Packs"]["UMM Default"],
            "UMM.first.Run.fbmod:True|UMM.second.Run.fbmod:True"
        );
        let mods_dir = frosty.join("Mods").join("MirrorsEdgeCatalyst");
        for n in [
            "UMM.first.Run.fbmod",
            "UMM.first.Run_01.archive",
            "UMM.second.Run.fbmod",
        ] {
            assert!(mods_dir.join(n).is_file(), "{n}");
        }

        // A mod for another game is refused.
        let dir = tmp.path().join("other");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Other.fbmod"), fbmod("Battlefield1", 1)).unwrap();
        s.import(GAME, &dir, ImportOptions::default(), DEFAULT_PROFILE)
            .unwrap();
        let profile = umm_store::load_profile(&s.data.game(GAME), DEFAULT_PROFILE).unwrap();
        let mods = s.frosty_mods(GAME, &profile);
        let err = s
            .prepare_frosty_with(&def, &profile, mods, &config, &mut |_| {})
            .unwrap_err();
        assert!(err.to_string().contains("for Battlefield1"), "{err}");
    }

    #[test]
    fn syncs_umms_copies_only() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Mods").join("Game");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Own.fbmod"), b"user's").unwrap();
        fs::write(dir.join("UMM.old.Gone.fbmod"), b"stale").unwrap();
        let src = tmp.path().join("One.fbmod");
        fs::write(&src, b"one").unwrap();
        let arc = tmp.path().join("One_01.archive");
        fs::write(&arc, b"arc").unwrap();
        let mods = [FrostyMod {
            owner: "a".into(),
            name: "UMM.a.One.fbmod".into(),
            source: src,
            archives: vec![("UMM.a.One_01.archive".into(), arc)],
        }];
        sync_mods(&dir, &mods).unwrap();
        let mut names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["Own.fbmod", "UMM.a.One.fbmod", "UMM.a.One_01.archive"]
        );
    }
}
