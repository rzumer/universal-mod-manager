//! Mods deployed as zips, for games that load each mod as an archive. A mod is deployed as one
//! zip of its files when its placement says so (`zip`, chosen in its deployment window), else
//! when the game's default is to (`zip_mods` in its definition, or what UMM knows of the game:
//! Your Only Move Is HUSTLE). UMM keeps the mod's files as it got them and makes the zip when
//! they change. Its placement then says what goes in the zip (the folder it starts from, and
//! files left out) and where the zip goes (`target`). A mod that is only zips (one packed in
//! another) goes in as those zips.

use crate::{CoreError, Result, Session};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use umm_deploy::GameLock;
use umm_deploy::{Plan, PlannedFile};
use umm_gamedef::{CompiledDef, GameDef, RelPath};
use umm_store::fsutil::{hash_file, IoCtx};
use umm_store::{GameDir, ModMeta, Placement, Profile};

/// Where UMM keeps the zips it makes, in the game's generated folder.
const ZIPS: &str = "zipped-mods";

/// Where a mod's zip goes in the game folder.
pub(crate) fn zip_target(folder: &str, mod_id: &str) -> String {
    let folder = folder.trim_matches('/');
    if folder.is_empty() {
        format!("{mod_id}.zip")
    } else {
        format!("{folder}/{mod_id}.zip")
    }
}

/// Whether a mod is deployed as a zip: as chosen for it, else as the game's default.
pub(crate) fn zipped(default: bool, meta: &ModMeta) -> bool {
    meta.placement
        .as_ref()
        .filter(|p| p.chosen)
        .and_then(|p| p.zip)
        .unwrap_or(default)
}

/// What UMM suggests for a mod's zip: in `folder`, from where the game wants it to start
/// (HUSTLE: the folder above the mod's `_metadata`), else the whole mod; nothing left out.
pub(crate) fn zip_suggestion(def: &GameDef, files: &[&str], folder: &str) -> Placement {
    let rels: Vec<RelPath> = files
        .iter()
        .filter_map(|f| RelPath::parse(f).ok())
        .collect();
    Placement {
        root: crate::games::integration(def)
            .and_then(|g| g.zip_root(&rels))
            .unwrap_or_default(),
        target: folder.to_string(),
        zip: Some(true),
        ..Default::default()
    }
}

/// What goes in a mod's zip, and where it goes: the placement chosen for it as a zip, else
/// the suggestion in `folder` (the game's). A placement for its files loose in the game folder
/// says nothing about its zip.
pub(crate) fn zip_placement(def: &GameDef, meta: &ModMeta, folder: &str) -> Placement {
    match meta
        .placement
        .clone()
        .filter(|p| p.chosen && p.zip == Some(true))
    {
        Some(p) => p,
        None => {
            let files: Vec<&str> = meta.files.keys().map(String::as_str).collect();
            zip_suggestion(def, &files, folder)
        }
    }
}

/// Where each file goes in the zip of `placement`: its root's content at the top.
pub(crate) fn inside_zip(placement: &Placement) -> umm_store::Placer {
    Placement {
        target: String::new(),
        ..placement.clone()
    }
    .placer()
}

/// The zips a mod is, when it is only zips (besides readmes): mods packed for the game, which
/// go in as they are.
fn packed_zips(meta: &ModMeta) -> Option<Vec<&str>> {
    let lower = |f: &str| f.to_ascii_lowercase();
    let zips: Vec<&str> = meta
        .files
        .keys()
        .map(String::as_str)
        .filter(|f| lower(f).ends_with(".zip"))
        .collect();
    let rest_docs = meta.files.keys().all(|f| {
        let f = lower(f);
        [".zip", ".txt", ".md"].iter().any(|e| f.ends_with(e))
    });
    (!zips.is_empty() && rest_docs).then_some(zips)
}

impl Session {
    /// The folder the game's mods go into as zips, when they do: its definition's `zip_mods`
    /// (empty: not), else what UMM knows of the game.
    pub(crate) fn zip_folder(&self, def: &GameDef) -> Option<String> {
        match &def.zip_mods {
            Some(f) => Some(f.trim().trim_matches('/').to_string()).filter(|f| !f.is_empty()),
            None => crate::games::integration(def)
                .and_then(|g| g.zip_mods())
                .map(String::from),
        }
    }

    /// The folder the game's mods go into as zips by default; `None` when they are deployed
    /// as files unless chosen otherwise for a mod.
    pub fn zip_mods(&self, game_id: &str) -> Result<Option<String>> {
        Ok(self.zip_folder(&self.def(game_id)?.def))
    }

    /// The folder UMM deploys the game's mods into as zips when its definition does not say:
    /// for a game it knows loads mods so.
    pub fn zip_mods_default(&self, game_id: &str) -> Result<Option<String>> {
        Ok(crate::games::integration(&self.def(game_id)?.def)
            .and_then(|g| g.zip_mods())
            .map(String::from))
    }

    /// Sets the folder the game's mods go into as zips (`Some("")`: deployed as files), or
    /// leaves it to what UMM knows of the game (`None`). Refused while mods are deployed.
    pub fn set_zip_mods(&self, game_id: &str, folder: Option<&str>) -> Result<GameDef> {
        let folder = folder.map(|f| f.trim().replace('\\', "/"));
        if let Some(f) = folder.as_deref().filter(|f| !f.is_empty()) {
            let check = f
                .strip_prefix('@')
                .map_or(f, |r| r.split_once('/').map_or("", |x| x.1));
            if !check.is_empty() {
                RelPath::parse(check).map_err(|e| {
                    CoreError::Invalid(format!("the folder \"{f}\" for mods' zips: {e}"))
                })?;
            }
        }
        let game = self.data.game(game_id);
        game.ensure()?;
        {
            let _lock = GameLock::acquire(&game)?;
            if game.journal_path().exists() {
                return Err(CoreError::Deployed(game_id.into()));
            }
        }
        self.edit_game_file(game_id, |text, origin| {
            umm_gamedef::edit::set_zip_mods(text, origin, folder.as_deref())
        })
    }

    /// Each mod on in the profile, as zips in the game's mods folder in place of its files.
    pub(crate) fn plan_zips(
        &self,
        def: &CompiledDef,
        profile: &Profile,
        plan: &mut Plan,
    ) -> Result<()> {
        let default = self.zip_folder(&def.def);
        let folder = default.clone().unwrap_or_default();
        let game = self.data.game(&def.def.id);
        let out = game.generated_dir().join(ZIPS);
        fs::create_dir_all(&out).ctx(|| format!("creating {}", out.display()))?;
        let mut made: Vec<PathBuf> = Vec::new();
        for id in profile.enabled_ids() {
            let Ok(meta) = umm_store::load_mod(&game, id) else {
                continue;
            };
            // Laid out by a package or an installer: deployed as it says.
            if meta.layout != umm_store::Layout::Raw
                || meta.thunderstore.is_some()
                || meta.fomod.is_some()
                || !zipped(default.is_some(), &meta)
            {
                continue;
            }
            let placement = zip_placement(&def.def, &meta, &folder);
            let zips: Vec<(PathBuf, String)> = match packed_zips(&meta) {
                Some(files) => files
                    .into_iter()
                    .map(|f| {
                        let name = f.rsplit('/').next().unwrap_or(f);
                        Ok((
                            RelPath::parse(f)?.to_path(&game.mod_files_dir(id)),
                            // Named after the mod too: two mods' zips may share a name.
                            zip_target(
                                &placement.target,
                                &format!("{id}-{}", name.trim_end_matches(".zip")),
                            ),
                        ))
                    })
                    .collect::<Result<_>>()?,
                None => match mod_zip(&game, &meta, &placement, &out)? {
                    Some(zip) => {
                        made.push(zip.clone());
                        vec![(zip, zip_target(&placement.target, id))]
                    }
                    None => Vec::new(),
                },
            };
            plan.files.retain(|f| f.owner != id);
            plan.conflicts
                .retain(|c| c.winner != id && !c.overridden.iter().any(|o| o == id));
            plan.skipped.retain(|s| s.owner != id);
            for (source, target) in zips {
                let target = RelPath::parse(&target)?;
                let hash = zip_hash(&source)?;
                let size = fs::metadata(&source)
                    .ctx(|| format!("reading {}", source.display()))?
                    .len();
                plan.files.retain(|f| f.target.key() != target.key());
                plan.files.push(PlannedFile {
                    target,
                    source,
                    owner: id.to_string(),
                    hash,
                    size,
                    writable: false,
                });
            }
        }
        plan.files.sort_by_key(|f| f.target.key());
        // Zips of mods' older files, or of mods off or gone.
        if let Ok(rd) = fs::read_dir(&out) {
            for e in rd.flatten() {
                let p = e.path();
                if !made
                    .iter()
                    .any(|m| *m == p || m.with_extension("hash") == p)
                {
                    let _ = fs::remove_file(&p);
                }
            }
        }
        Ok(())
    }
}

/// The zip of what goes in a mod's (see [`zip_placement`]), made unless already there, named
/// by what is in it. `None` when nothing does.
fn mod_zip(
    game: &GameDir,
    meta: &ModMeta,
    placement: &Placement,
    out: &Path,
) -> Result<Option<PathBuf>> {
    let placer = inside_zip(placement);
    let mut inside: Vec<(&str, String)> = Vec::new();
    for f in meta.files.keys() {
        if let Ok(p) = placer.place(&RelPath::parse(f)?) {
            inside.push((f.as_str(), p.to_string()));
        }
    }
    if inside.is_empty() {
        return Ok(None);
    }
    let mut list = String::new();
    for (f, at) in &inside {
        list.push_str(&format!("{f}\n{at}\n{}\n", meta.files[*f].hash));
    }
    let key = &crate::digest::md5_hex(list.as_bytes())[..16];
    let zip = out.join(format!("{}-{key}.zip", meta.id));
    if zip.is_file() {
        return Ok(Some(zip));
    }
    let tmp = out.join(format!("{}-{key}.zip.tmp", meta.id));
    let files_dir = game.mod_files_dir(&meta.id);
    let failed =
        |e: zip::result::ZipError| CoreError::Invalid(format!("zipping {}: {e}", meta.name));
    let written = (|| -> Result<()> {
        let f = fs::File::create(&tmp).ctx(|| format!("creating {}", tmp.display()))?;
        let mut z = zip::ZipWriter::new(std::io::BufWriter::new(f));
        // Stored, not compressed: what mods hold is mostly compressed already, and games
        // read it either way.
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(true);
        for (f, at) in &inside {
            let src = RelPath::parse(f)?.to_path(&files_dir);
            z.start_file(at.as_str(), opts).map_err(failed)?;
            let mut r = fs::File::open(&src).ctx(|| format!("reading {}", src.display()))?;
            std::io::copy(&mut r, &mut z).ctx(|| format!("zipping {}", src.display()))?;
        }
        let mut w = z.finish().map_err(failed)?;
        w.flush().ctx(|| format!("writing {}", tmp.display()))?;
        Ok(())
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fs::rename(&tmp, &zip).ctx(|| format!("writing {}", zip.display()))?;
    Ok(Some(zip))
}

/// A zip's hash, kept beside one UMM made so it is not read again at each deploy.
fn zip_hash(zip: &Path) -> Result<String> {
    let ours = zip
        .parent()
        .and_then(|p| p.file_name())
        .is_some_and(|n| n == ZIPS);
    let kept = zip.with_extension("hash");
    if ours {
        if let Ok(h) = fs::read_to_string(&kept) {
            return Ok(h.trim().to_string());
        }
    }
    let h = hash_file(zip).ctx(|| format!("hashing {}", zip.display()))?;
    if ours {
        let _ = fs::write(&kept, &h);
    }
    Ok(h)
}
