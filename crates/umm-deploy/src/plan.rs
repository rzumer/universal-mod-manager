use crate::DeployError;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use umm_gamedef::{CompiledDef, RelPath, IN_GAME_BACKUP_DIR};
use umm_store::versions::load_mod_version;
use umm_store::{GameDir, Layout, Profile, StoreError};

/// Which stored file goes to which game path. Pure: reads the store, never the game folder.
#[derive(Debug, Clone)]
pub struct Plan {
    pub game: String,
    pub profile: String,
    /// Sorted by target path.
    pub files: Vec<PlannedFile>,
    pub conflicts: Vec<Conflict>,
    pub skipped: Vec<Skipped>,
    /// Files outside the game folder written while deployed (a game's plugin list).
    pub external: Vec<PlannedExternal>,
    /// Ini settings outside the game folder set while deployed.
    pub ini: Vec<PlannedIni>,
    /// Entries added to lists in files outside the game folder while deployed.
    pub lists: Vec<PlannedList>,
    /// The game definition's folders outside the game folder, resolved: name → absolute
    /// path. A target `@<name>/...` goes there (see [`umm_gamedef::folder_of`]).
    pub folders: BTreeMap<String, PathBuf>,
    /// Mods' files over protected game files: those left out, and those allowed.
    pub protected: Vec<ProtectedFile>,
    /// Targets (by [`RelPath::key`]) placed from a profile's copy of a mod's settings file:
    /// the game's edits to them are saved back into that copy when mods are restored.
    pub keep_edits: std::collections::BTreeSet<String>,
    /// Folders in the game folder the game makes because of files deployed (Left 4 Dead's
    /// `materials/vgui/addons/<addon>.vpk/`, the thumbnail it takes out of an addon). One
    /// that does not exist yet is the profile's: what the game puts in it is kept aside with
    /// the profile when mods are restored, and put back the next time.
    pub derived: Vec<RelPath>,
}

/// An ini setting UMM sets while mods are deployed. Skipped when the file does not exist (the
/// game has not written it yet) or already has the value.
#[derive(Debug, Clone)]
pub struct PlannedIni {
    /// Absolute.
    pub path: PathBuf,
    pub format: umm_gamedef::SettingFormat,
    pub section: String,
    pub key: String,
    pub value: String,
    /// Create the file when missing (and delete it again afterwards if nothing else was added).
    pub create: bool,
}

/// Entries UMM adds to a list block of a file outside the game folder while mods are
/// deployed (Crusader Kings II's `last_mods={...}` in `settings.txt`), and takes out again
/// afterwards; the rest of the file is the game's. The file is created when missing.
#[derive(Debug, Clone)]
pub struct PlannedList {
    /// Absolute.
    pub path: PathBuf,
    pub key: String,
    pub entries: Vec<String>,
    pub format: crate::ListFormat,
    /// An entry the list has already (the same by [`crate::ListFormat::id`]) but written
    /// otherwise is replaced by UMM's while deployed (Terraria's resource pack turned off),
    /// and put back afterwards. Otherwise the list's own is left as it is.
    pub replace: bool,
}

/// A file outside the game folder that UMM writes while mods are deployed.
#[derive(Debug, Clone)]
pub struct PlannedExternal {
    /// Absolute.
    pub path: PathBuf,
    /// UMM's version of it, already written in the data folder.
    pub source: PathBuf,
    pub hash: String,
    /// For a list of names (a plugin list): the entries the game itself may add or keep while
    /// playing (lower-cased). A version holding only these, besides comments, is the game's
    /// own bookkeeping, not a change to set aside. Empty: any change is set aside.
    pub tolerated: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PlannedFile {
    pub target: RelPath,
    pub source: PathBuf,
    pub owner: String,
    pub hash: String,
    pub size: u64,
    /// Always copied, never hardlinked, because the game writes to it.
    pub writable: bool,
}

#[derive(Debug, Clone)]
pub struct Conflict {
    pub target: RelPath,
    pub winner: String,
    /// Lower-priority mods whose copy of this file is not used, lowest first.
    pub overridden: Vec<String>,
}

/// A mod's file that would replace a game file the game definition protects (its exe): left
/// out unless the mod is allowed to replace it.
#[derive(Debug, Clone)]
pub struct ProtectedFile {
    pub owner: String,
    /// In the mod.
    pub file: String,
    /// In the game folder.
    pub target: RelPath,
    /// Allowed for this mod, so deployed.
    pub allowed: bool,
}

/// Why a Frosty mod's files are not placed in the game folder.
pub const FROSTY_REASON: &str = "a Frosty mod: Frosty Mod Manager applies it as the game starts";

/// Whether a mod's file is a Frosty mod (`.fbmod`), by its name.
pub fn is_fbmod(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".fbmod")
}

#[derive(Debug, Clone)]
pub struct Skipped {
    pub owner: String,
    pub file: String,
    pub reason: String,
}

struct Entry {
    file: PlannedFile,
    overridden: Vec<String>,
}

/// Priority, lowest first: the loader, then the profile's enabled mods in order.
/// For each target path, the highest-priority source wins.
/// The files a profile deploys. `root`, the game folder, tells protected game files (which
/// are never replaced) from new files that only match a protected pattern; without it, every
/// match is left out.
pub fn build_plan(
    game: &GameDir,
    def: &CompiledDef,
    profile: &Profile,
    root: Option<&Path>,
) -> Result<Plan, DeployError> {
    // The loader's pack the user imported, laid out like the game folder. Without Thunderstore
    // it is the only pack, always deployed; with it, it replaces Thunderstore's pack when the
    // profile has it on.
    let ts = def.def.ts_loader().is_some();
    let loader = def.def.loader.as_ref().and_then(|l| {
        let own = l.own_pack();
        match l.source_mod() {
            _ if ts => profile
                .enabled()
                .any(|e| e.id == own)
                .then(|| own.to_string()),
            Some(id) => Some(id.to_string()),
            None => None,
        }
    });
    // Each mod, the version the profile is pinned to (`None`: its latest), and whether it is
    // laid out like the game folder.
    let mut sources: Vec<(String, Option<String>, bool)> = Vec::new();
    if let Some(l) = &loader {
        // The loader pack is laid out like the game folder, so it skips the install rules.
        sources.push((l.clone(), profile.pin(l).map(str::to_string), true));
    }
    for e in profile.enabled() {
        if Some(e.id.as_str()) != loader.as_deref() {
            sources.push((e.id.clone(), e.version.clone(), false));
        }
    }

    let mut entries: BTreeMap<String, Entry> = BTreeMap::new();
    let mut skipped = Vec::new();
    let mut protected = Vec::new();
    for (id, version, identity) in &sources {
        let (meta, dir) = match load_mod_version(game, id, version.as_deref()) {
            Ok(m) => m,
            Err(StoreError::ModNotFound(m)) => return Err(DeployError::MissingMod(m)),
            Err(e) => return Err(e.into()),
        };
        let files_root = dir.join("files");
        if meta.thunderstore.is_some() && !ts {
            // Laid out for the game's loader from Thunderstore; meaningless in any other setup.
            skipped.push(Skipped {
                owner: id.clone(),
                file: "(all files)".into(),
                reason: "installed from Thunderstore; needs the game's mod loader from there"
                    .into(),
            });
            continue;
        }
        let ts_pack = meta
            .thunderstore
            .as_ref()
            .is_some_and(|t| t.loader && !umm_gamedef::is_companion_loader(&t.full_name));
        if let Some(own) = loader.as_ref().filter(|_| ts && ts_pack) {
            skipped.push(Skipped {
                owner: id.clone(),
                file: "(all files)".into(),
                reason: format!("replaced by your own pack, the mod \"{own}\""),
            });
            continue;
        }
        let identity = *identity || meta.layout == Layout::Game;
        // The protected game files it may replace: allowed for the mod, so for every version
        // of it (a pinned one reads them from the mod's own record).
        let allowed = match version {
            Some(_) => umm_store::load_mod(game, id)
                .map(|m| m.replaces)
                .unwrap_or_else(|_| meta.replaces.clone()),
            None => meta.replaces.clone(),
        };
        // Each stored file to deploy, and its path before the install rules: from the mod's
        // FOMOD choices, its placement, or as stored.
        let mut items: Vec<(&String, RelPath)> = Vec::new();
        match &meta.fomod {
            Some(f) if !identity && !f.done => {
                skipped.push(Skipped {
                    owner: id.clone(),
                    file: "(all files)".into(),
                    reason: "its installer's options have not been chosen yet".into(),
                });
                continue;
            }
            Some(f) if !identity => {
                let base = meta
                    .placement
                    .as_ref()
                    .map(|p| RelPath::parse(&p.target))
                    .transpose()?
                    .unwrap_or_else(|| RelPath::parse("").expect("empty path"));
                for m in &f.files {
                    let Some((file, _)) = meta.files.get_key_value(&m.source) else {
                        return Err(DeployError::MissingMod(format!("{id} ({})", m.source)));
                    };
                    items.push((file, base.join(&RelPath::parse(&m.destination)?)));
                }
            }
            _ => {
                let placer = meta
                    .placement
                    .as_ref()
                    .filter(|_| !identity)
                    .map(|p| p.placer());
                for file in meta.files.keys() {
                    let rel = RelPath::parse(file)?;
                    let placed = match &placer {
                        Some(p) => match p.place(&rel) {
                            Ok(placed) => placed,
                            Err(why) => {
                                skipped.push(Skipped {
                                    owner: id.clone(),
                                    file: file.clone(),
                                    reason: why.reason().to_string(),
                                });
                                continue;
                            }
                        },
                        None => rel,
                    };
                    items.push((file, placed));
                }
            }
        }
        let has_fbmod = meta.files.keys().any(|f| is_fbmod(f));
        for (file, placed) in items {
            let rec = &meta.files[file];
            let rel = RelPath::parse(file)?;
            let skip = |reason: &str| Skipped {
                owner: id.clone(),
                file: file.clone(),
                reason: reason.to_string(),
            };
            // A Frosty mod and its resources: Frosty Mod Manager applies them as the game starts.
            if is_fbmod(file) || (has_fbmod && file.to_ascii_lowercase().ends_with(".archive")) {
                skipped.push(skip(FROSTY_REASON));
                continue;
            }
            let target = if identity {
                Some(placed)
            } else {
                def.map_mod_file(id, &placed)?
            };
            let Some(target) = target else {
                skipped.push(skip("no install rule matches"));
                continue;
            };
            if target.is_root() {
                skipped.push(skip("maps to the game folder itself"));
                continue;
            }
            if target
                .first()
                .is_some_and(|c| c.eq_ignore_ascii_case(IN_GAME_BACKUP_DIR))
            {
                skipped.push(skip("reserved for UMM backups"));
                continue;
            }
            if def.is_protected(&target) && root.is_none_or(|r| target.to_path(r).exists()) {
                let is_allowed = allowed
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(target.as_str()));
                protected.push(ProtectedFile {
                    owner: id.clone(),
                    file: file.clone(),
                    target: target.clone(),
                    allowed: is_allowed,
                });
                if !is_allowed {
                    skipped.push(skip(&format!(
                        "{target} is a game file protected by the game definition"
                    )));
                    continue;
                }
            }
            let planned = PlannedFile {
                writable: def.is_writable(&target),
                source: rel.to_path(&files_root),
                owner: id.clone(),
                hash: rec.hash.clone(),
                size: rec.size,
                target,
            };
            match entries.get_mut(&planned.target.key()) {
                Some(e) => {
                    let loser = std::mem::replace(&mut e.file, planned);
                    e.overridden.push(loser.owner);
                }
                None => {
                    entries.insert(
                        planned.target.key(),
                        Entry {
                            file: planned,
                            overridden: vec![],
                        },
                    );
                }
            }
        }
    }

    // A file and a folder with the same path cannot both be deployed.
    let keys: Vec<String> = entries.keys().cloned().collect();
    for k in &keys {
        let prefix = format!("{k}/");
        if keys.iter().any(|other| other.starts_with(&prefix)) {
            let e = &entries[k];
            return Err(DeployError::TargetIsFile(e.file.target.to_string()));
        }
    }

    let mut files = Vec::new();
    let mut conflicts = Vec::new();
    for (_, e) in entries {
        if !e.overridden.is_empty() {
            conflicts.push(Conflict {
                target: e.file.target.clone(),
                winner: e.file.owner.clone(),
                overridden: e.overridden,
            });
        }
        files.push(e.file);
    }
    Ok(Plan {
        game: game.id.clone(),
        profile: profile.name.clone(),
        files,
        conflicts,
        skipped,
        external: Vec::new(),
        ini: Vec::new(),
        lists: Vec::new(),
        folders: BTreeMap::new(),
        protected,
        keep_edits: Default::default(),
        derived: Vec::new(),
    })
}
