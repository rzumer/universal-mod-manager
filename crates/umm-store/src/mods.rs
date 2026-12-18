//! Importing mods into the store. A stored mod is never modified after import:
//! `mods/<id>/files/` holds its content and `mods/<id>/mod.toml` its metadata and file hashes.

use crate::fsutil::{self, clear_readonly, hash_file, IoCtx};
use crate::placement::Placement;
use crate::{read_toml, write_toml, GameDir, Result, StoreError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use umm_gamedef::{is_valid_id, RelPath};
use walkdir::WalkDir;
use zip::CompressionMethod;

pub const MOD_META_FILE: &str = "mod.toml";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModMeta {
    pub id: String,
    pub name: String,
    /// What the user wrote about the mod (one imported by hand, which comes with none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The user named it: an import over it (an update) keeps its name.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renamed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub imported_unix: u64,
    /// How the files are laid out; see [`Layout`].
    #[serde(default, skip_serializing_if = "Layout::is_raw")]
    pub layout: Layout,
    /// Set for packages installed from Thunderstore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thunderstore: Option<ThunderstoreMeta>,
    /// Set for files installed from Nexus Mods.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nexus: Option<NexusMeta>,
    /// Set for files installed from GameBanana.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gamebanana: Option<GameBananaMeta>,
    /// Set for files installed from mod.io.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modio: Option<ModIoMeta>,
    /// The other mods a mod from Nexus Mods, GameBanana or mod.io needs, as its site lists
    /// them. `None`: not known yet (installed before UMM kept them, or the site could not be
    /// asked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires: Option<Vec<Requirement>>,
    /// Where the files go, for a mod not laid out like the game folder. Applies before the
    /// install rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<Placement>,
    /// Game files this mod may replace although the game definition protects them (a patch
    /// that ships a rebuilt exe), by their path in the game folder: allowed one by one. Put
    /// back like any other replaced file afterwards.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaces: Vec<String>,
    /// For a mod with a FOMOD installer: the choices made and the files they install, which
    /// replace the placement's folder and skip list (its game folder still applies).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fomod: Option<FomodMeta>,
    /// Path inside the mod (`/`-separated) → size and hash.
    pub files: BTreeMap<String, FileRecord>,
}

/// A mod another needs, as the site the other came from lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    pub name: String,
    /// The mod on the same site, for the same game: its number there. `None` for one hosted
    /// elsewhere, which UMM cannot check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mod_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What its author says about it ("only for the Steam version").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Whether a mod's files still go through the game definition's install rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// As imported: the install rules decide where each file goes.
    #[default]
    Raw,
    /// Already laid out relative to the game folder (Thunderstore packages).
    Game,
}

impl Layout {
    pub fn is_raw(&self) -> bool {
        *self == Layout::Raw
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThunderstoreMeta {
    pub community: String,
    /// `Owner-Name`.
    pub full_name: String,
    pub version: String,
    /// `Owner-Name-1.2.3`, as the package's manifest lists them.
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    /// The package is a mod loader (the BepInEx pack).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loader: bool,
}

/// Where a mod from Nexus Mods came from: one file of one mod there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NexusMeta {
    /// The game's domain name on Nexus (`stardewvalley`).
    pub domain: String,
    /// The game's number on Nexus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<u64>,
    pub mod_id: u64,
    pub file_id: u64,
    /// The file's name on Nexus ("Main File", "Glow Extras").
    pub file_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// `MAIN`, `OPTIONAL`, ...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// Where a mod from GameBanana came from: one file of one mod there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBananaMeta {
    /// The game's number on GameBanana.
    pub game_id: u64,
    pub mod_id: u64,
    pub file_id: u64,
    /// The archive's name there (`mymod_v2.zip`).
    pub file_name: String,
    /// When the file was added there (Unix time), to tell newer uploads by.
    #[serde(default)]
    pub file_added: u64,
    /// The mod's version when the file was installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The file's MD5 checksum (lower-case hex), as GameBanana gave it and the download
    /// matched.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub md5: String,
}

/// Where a mod from mod.io came from: one file (version) of one mod there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModIoMeta {
    /// The game's id on mod.io.
    pub game_id: u64,
    pub mod_id: u64,
    pub file_id: u64,
    /// The archive's name there (`mymod_v2.zip`).
    pub file_name: String,
    /// When the file was added there (Unix time), to tell newer ones by.
    #[serde(default)]
    pub file_added: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The file's MD5 checksum (lower-case hex), as mod.io gave it and the download matched.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub md5: String,
}

/// A mod's FOMOD installer, as it was run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FomodMeta {
    /// The folder inside the mod holding `fomod/`; empty for the mod's top.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub root: String,
    /// False until the user has chosen its options: until then nothing of the mod deploys.
    #[serde(default)]
    pub done: bool,
    /// The options chosen, by step, group and option name; replayed on an update.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<FomodChoice>,
    /// The files those choices install: path inside the mod → path in the mod's game folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FomodFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FomodChoice {
    pub step: String,
    pub group: String,
    pub plugins: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FomodFile {
    pub source: String,
    pub destination: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    pub size: u64,
    pub hash: String,
}

#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    pub id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub source: Option<String>,
    /// Unwrap a single top-level folder (`MyMod-1.2/...`) unless its name is in `keep_top_dirs`.
    pub unwrap: bool,
    /// Folder names that are real content, not wrappers (e.g. `BepInEx`). Case-insensitive.
    pub keep_top_dirs: Vec<String>,
    pub layout: Layout,
    pub thunderstore: Option<ThunderstoreMeta>,
    pub nexus: Option<NexusMeta>,
    pub gamebanana: Option<GameBananaMeta>,
    pub modio: Option<ModIoMeta>,
    /// The mods it needs; see [`ModMeta::requires`].
    pub requires: Option<Vec<Requirement>>,
    /// Replace an existing mod with the same id (an update). The old one is removed only once
    /// the new one is fully stored.
    pub replace: bool,
    /// On a replace, keep the replaced version in the mod's `versions/` folder, for profiles
    /// pinned to it (see [`crate::versions`]). Versions no profile pins are pruned later.
    pub keep_replaced: bool,
    /// Files kept beside the mod in `package/`, by plain file name (a Thunderstore package's
    /// manifest, icon and readme). Never deployed; names with a path in them are ignored.
    pub package_files: std::collections::BTreeMap<String, Vec<u8>>,
    /// The source is a folder UMM laid out for this import (on the data folder's drive): it
    /// is moved into the store, not copied, so the files take their space once.
    pub move_source: bool,
}

/// Writes `opts.package_files` into the staged mod's `package/` folder.
fn stage_package_files(new_dir: &Path, opts: &ImportOptions) -> Result<()> {
    let files: Vec<_> = opts
        .package_files
        .iter()
        .filter(|(n, _)| {
            !n.contains(['/', '\\']) && umm_gamedef::RelPath::parse(n).is_ok_and(|r| r.depth() == 1)
        })
        .collect();
    if files.is_empty() {
        return Ok(());
    }
    let dir = new_dir.join("package");
    fs::create_dir_all(&dir).ctx(|| format!("creating {}", dir.display()))?;
    for (name, body) in files {
        let p = dir.join(name);
        fs::write(&p, body).ctx(|| format!("writing {}", p.display()))?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileIssue {
    Missing(String),
    Changed(String),
    Extra(String),
}

impl std::fmt::Display for FileIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileIssue::Missing(p) => write!(f, "missing: {p}"),
            FileIssue::Changed(p) => write!(f, "changed: {p}"),
            FileIssue::Extra(p) => write!(f, "unexpected file: {p}"),
        }
    }
}

pub fn slugify(s: &str) -> String {
    umm_gamedef::slug(s).unwrap_or_else(|| "mod".into())
}

/// The id and name a mod imported from `src` gets.
fn id_and_name(src: &Path, opts: &ImportOptions) -> Result<(String, String)> {
    // A folder's whole name ("Cool Mod 1.0"); an archive's name without its extension.
    let base = if src.is_dir() {
        src.file_name()
    } else {
        src.file_stem()
    };
    let stem = base
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = opts.name.clone().unwrap_or_else(|| stem.clone());
    let id = opts.id.clone().unwrap_or_else(|| slugify(&name));
    if !is_valid_id(&id) {
        return Err(StoreError::InvalidId(id));
    }
    Ok((id, name))
}

/// Builds a complete mod folder for `src` at `out` (its files, `mod.toml` and package files),
/// using `staging` for scratch.
pub(crate) fn stage_into(
    src: &Path,
    staging: &Path,
    out: &Path,
    opts: &ImportOptions,
) -> Result<ModMeta> {
    let (id, name) = id_and_name(src, opts)?;
    let meta = stage_mod(src, staging, out, &id, name, opts)?;
    stage_package_files(out, opts)?;
    Ok(meta)
}

pub fn import_mod(game: &GameDir, src: &Path, opts: &ImportOptions) -> Result<ModMeta> {
    game.ensure()?;
    let (id, name) = id_and_name(src, opts)?;
    let dest = game.mod_dir(&id);
    if dest.exists() && !opts.replace {
        return Err(StoreError::ModExists(id));
    }

    let staging = game.staging_dir().join(fsutil::unique_suffix());
    fs::create_dir_all(&staging).ctx(|| format!("creating {}", staging.display()))?;
    if dest.exists() {
        // An update: build the new mod beside the old one, then swap them.
        let result = (|| -> Result<ModMeta> {
            let new_dir = staging.join("new");
            let meta = stage_mod(src, &staging, &new_dir, &id, name, opts)?;
            stage_package_files(&new_dir, opts)?;
            // The other stored versions stay with the mod, and the replaced one joins them
            // when asked to.
            let kept = crate::versions::carry_versions(&dest, &new_dir, opts.keep_replaced)?;
            let old = staging.join("old");
            let swapped = fsutil::rename_dir(&dest, &old)
                .ctx(|| format!("moving {} aside", dest.display()))
                .and_then(|()| {
                    fsutil::rename_dir(&new_dir, &dest).or_else(|e| {
                        let _ = fsutil::rename_dir(&old, &dest);
                        Err(e).ctx(|| format!("moving the update into {}", dest.display()))
                    })
                });
            if let Err(e) = swapped {
                crate::versions::uncarry_versions(&dest, &new_dir, &kept);
                return Err(e.into());
            }
            Ok(meta)
        })();
        let _ = remove_tree(&staging);
        return result;
    }
    let result = (|| -> Result<ModMeta> {
        let new_dir = staging.join("new");
        let meta = stage_mod(src, &staging, &new_dir, &id, name, opts)?;
        stage_package_files(&new_dir, opts)?;
        fs::create_dir_all(game.mods_dir()).ctx(|| "creating the mods folder".to_string())?;
        fsutil::rename_dir(&new_dir, &dest)
            .ctx(|| format!("moving mod into {}", dest.display()))?;
        Ok(meta)
    })();
    let _ = remove_tree(&staging);
    result
}

fn remove_tree(p: &Path) -> io::Result<()> {
    fs::remove_dir_all(p)
}

/// Builds a complete mod folder (`files/` + `mod.toml`) at `out`, using `staging` for scratch.
fn stage_mod(
    src: &Path,
    staging: &Path,
    out: &Path,
    id: &str,
    name: String,
    opts: &ImportOptions,
) -> Result<ModMeta> {
    let content = staging.join("content");
    // The files' sizes and hashes, taken as they are written: reading thousands of files
    // just written again is slow on Windows, which scans each one as it is opened.
    let mut written = Written::default();
    if src.is_dir() && opts.move_source {
        fs::create_dir_all(staging).ctx(|| format!("creating {}", staging.display()))?;
        // Another drive, or something in the way: copied after all.
        if fsutil::rename_dir(src, &content).is_err() {
            copy_tree(src, &content, &mut written)?;
        }
    } else if src.is_dir() {
        copy_tree(src, &content, &mut written)?;
    } else {
        match archive_kind(src) {
            Some(ArchiveKind::Zip) => extract_zip_into(src, &content, &mut written)?,
            Some(ArchiveKind::SevenZip) => extract_7z(src, &content)?,
            Some(ArchiveKind::Rar) => extract_rar(src, &content)?,
            None => return Err(StoreError::Unsupported(src.to_path_buf())),
        }
    }
    let root = if opts.unwrap {
        unwrap_root(&content, &opts.keep_top_dirs)?
    } else {
        content
    };
    let files = index_written(&root, &written)?;
    if files.is_empty() {
        return Err(StoreError::EmptyMod);
    }
    fs::create_dir_all(out).ctx(|| format!("creating {}", out.display()))?;
    let files_dir = out.join("files");
    fsutil::rename_dir(&root, &files_dir)
        .ctx(|| format!("moving mod into {}", files_dir.display()))?;
    let meta = ModMeta {
        id: id.to_string(),
        name,
        description: None,
        renamed: false,
        version: opts.version.clone(),
        // Only a remote origin is worth recording: an imported file or folder's content is
        // copied into the store, so its original path says nothing useful.
        source: opts.source.clone(),
        imported_unix: fsutil::unix_now(),
        layout: opts.layout,
        thunderstore: opts.thunderstore.clone(),
        nexus: opts.nexus.clone(),
        gamebanana: opts.gamebanana.clone(),
        modio: opts.modio.clone(),
        requires: opts.requires.clone(),
        placement: None,
        replaces: Vec::new(),
        fomod: None,
        files,
    };
    write_toml(&out.join(MOD_META_FILE), &meta)?;
    Ok(meta)
}

/// Files written into a mod's staging folder, with their size and hash, by their full path
/// in lower case (a later file differing only in case replaces an earlier one, as on disk).
#[derive(Default)]
struct Written(std::collections::HashMap<String, FileRecord>);

impl Written {
    fn key(p: &Path) -> String {
        p.to_string_lossy().replace('\\', "/").to_lowercase()
    }
}

/// A writer that hashes and counts what goes through it.
struct HashingWriter<W> {
    inner: W,
    hasher: blake3::Hasher,
    size: u64,
}

impl<W: Write> HashingWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: blake3::Hasher::new(),
            size: 0,
        }
    }

    fn record(&self) -> FileRecord {
        FileRecord {
            size: self.size,
            hash: format!("b3:{}", self.hasher.finalize().to_hex()),
        }
    }
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Copies a file with its permissions, as `fs::copy` does (a program stays executable on
/// Unix), noting its size and hash.
fn copy_hashed(from: &Path, to: &Path, written: &mut Written) -> io::Result<()> {
    let mut src = File::open(from)?;
    let mut out = HashingWriter::new(io::BufWriter::with_capacity(1 << 16, File::create(to)?));
    io::copy(&mut src, &mut out)?;
    out.flush()?;
    fs::set_permissions(to, src.metadata()?.permissions())?;
    written.0.insert(Written::key(to), out.record());
    Ok(())
}

fn copy_tree(src: &Path, dst: &Path, written: &mut Written) -> Result<()> {
    for entry in WalkDir::new(src).follow_links(false) {
        let entry = entry.map_err(|e| {
            let p = e.path().map(Path::to_path_buf).unwrap_or_default();
            StoreError::Io(crate::IoError {
                context: format!("reading {}", p.display()),
                source: e
                    .into_io_error()
                    .unwrap_or_else(|| io::Error::other("walk error")),
            })
        })?;
        let ft = entry.file_type();
        if ft.is_symlink() {
            return Err(StoreError::Symlink(entry.path().to_path_buf()));
        }
        let rel = entry.path().strip_prefix(src).unwrap_or(entry.path());
        let rel = RelPath::from_path(rel)?;
        let out = rel.to_path(dst);
        if ft.is_dir() {
            fs::create_dir_all(&out).ctx(|| format!("creating {}", out.display()))?;
        } else {
            copy_hashed(entry.path(), &out, written)
                .ctx(|| format!("copying {}", entry.path().display()))?;
            clear_readonly(&out).ctx(|| format!("updating {}", out.display()))?;
        }
    }
    Ok(())
}

/// Archive formats mods come in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    SevenZip,
    Rar,
}

/// The archive format of a file, by its extension.
pub fn archive_kind(p: &Path) -> Option<ArchiveKind> {
    let ext = p.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "zip" => Some(ArchiveKind::Zip),
        "7z" => Some(ArchiveKind::SevenZip),
        "rar" => Some(ArchiveKind::Rar),
        _ => None,
    }
}

impl ArchiveKind {
    pub fn extension(self) -> &'static str {
        match self {
            ArchiveKind::Zip => "zip",
            ArchiveKind::SevenZip => "7z",
            ArchiveKind::Rar => "rar",
        }
    }
}

/// The archive format of a file, by its first bytes: for files saved under a name that says
/// nothing (a download a page handed over without one, saved as `<id>.txt`).
pub fn sniff_archive(p: &Path) -> Option<ArchiveKind> {
    use std::io::Read;
    let mut head = [0u8; 8];
    let n = fs::File::open(p).and_then(|mut f| f.read(&mut head)).ok()?;
    let head = &head[..n];
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        Some(ArchiveKind::Zip)
    } else if head.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        Some(ArchiveKind::SevenZip)
    } else if head.starts_with(b"Rar!\x1A\x07") {
        Some(ArchiveKind::Rar)
    } else {
        None
    }
}

/// An archive saved under a name that does not say what it is, renamed with its format's
/// extension (`<id>.txt` → `<id>.7z`). Other files, and archives named as such, are left
/// as they are. Returns the file's path afterwards.
pub fn name_archive(p: &Path) -> PathBuf {
    if archive_kind(p).is_some() {
        return p.to_path_buf();
    }
    let Some(kind) = sniff_archive(p) else {
        return p.to_path_buf();
    };
    let named = p.with_extension(kind.extension());
    match fs::rename(p, &named) {
        Ok(()) => named,
        Err(_) => p.to_path_buf(),
    }
}

/// Where an archive entry named `name` goes under `dst`; refused if it would leave `dst`.
/// `None` for the archive's root itself.
fn entry_path(dst: &Path, name: &str) -> Result<Option<PathBuf>> {
    let rel = RelPath::parse(name).map_err(|_| StoreError::UnsafeEntry(name.to_string()))?;
    Ok((!rel.is_root()).then(|| rel.to_path(dst)))
}

fn archive_err(src: &Path, e: impl std::fmt::Display) -> StoreError {
    StoreError::Archive {
        path: src.to_path_buf(),
        message: e.to_string(),
    }
}

fn extract_7z(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst).ctx(|| format!("creating {}", dst.display()))?;
    let mut reader = sevenz_rust2::ArchiveReader::open(src, sevenz_rust2::Password::empty())
        .map_err(|e| archive_err(src, e))?;
    // Errors writing files are kept here: the reader's own error type cannot carry them.
    let mut failed: Option<StoreError> = None;
    let result = reader.for_each_entries(|entry, data| {
        let out = match entry_path(dst, entry.name()) {
            Ok(Some(out)) => out,
            Ok(None) => return Ok(true),
            Err(e) => {
                failed = Some(e);
                return Ok(false);
            }
        };
        let mut write = || -> Result<()> {
            if entry.is_directory() {
                fs::create_dir_all(&out).ctx(|| format!("creating {}", out.display()))?;
                return Ok(());
            }
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).ctx(|| format!("creating {}", parent.display()))?;
            }
            let mut o = File::create(&out).ctx(|| format!("creating {}", out.display()))?;
            io::copy(data, &mut o).ctx(|| format!("extracting {}", entry.name()))?;
            Ok(())
        };
        match write() {
            Ok(()) => Ok(true),
            Err(e) => {
                failed = Some(e);
                Ok(false)
            }
        }
    });
    if let Some(e) = failed {
        return Err(e);
    }
    result.map_err(|e| archive_err(src, e))
}

fn extract_rar(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst).ctx(|| format!("creating {}", dst.display()))?;
    let mut archive = unrar::Archive::new(src)
        .open_for_processing()
        .map_err(|e| archive_err(src, e))?;
    while let Some(header) = archive.read_header().map_err(|e| archive_err(src, e))? {
        let name = header.entry().filename.to_string_lossy().into_owned();
        let out = entry_path(dst, &name)?;
        archive = match out {
            Some(out) if header.entry().is_file() => {
                if let Some(parent) = out.parent() {
                    fs::create_dir_all(parent).ctx(|| format!("creating {}", parent.display()))?;
                }
                header.extract_to(&out).map_err(|e| archive_err(src, e))?
            }
            Some(out) => {
                fs::create_dir_all(&out).ctx(|| format!("creating {}", out.display()))?;
                header.skip().map_err(|e| archive_err(src, e))?
            }
            None => header.skip().map_err(|e| archive_err(src, e))?,
        };
    }
    Ok(())
}

/// Unpacks a zip archive into `dst`, refusing entries that would leave it.
pub fn extract_zip(src: &Path, dst: &Path) -> Result<()> {
    extract_zip_into(src, dst, &mut Written::default())
}

fn extract_zip_into(src: &Path, dst: &Path, written: &mut Written) -> Result<()> {
    let f = File::open(src).ctx(|| format!("opening {}", src.display()))?;
    let mut zip = zip::ZipArchive::new(f)?;
    fs::create_dir_all(dst).ctx(|| format!("creating {}", dst.display()))?;
    for i in 0..zip.len() {
        // In a method the zip crate cannot decompress: read raw, and unpacked here.
        let other = Some(zip.by_index_raw(i)?.compression()).filter(|m| OTHER_METHODS.contains(m));
        let mut entry = match other {
            Some(_) => zip.by_index_raw(i)?,
            None => zip.by_index(i)?,
        };
        let Some(name) = entry.enclosed_name() else {
            let raw = String::from_utf8_lossy(entry.name_raw()).into_owned();
            return Err(StoreError::UnsafeEntry(raw));
        };
        let rel = RelPath::from_path(&name)?;
        if rel.is_root() {
            continue;
        }
        let out = rel.to_path(dst);
        if entry.is_dir() {
            fs::create_dir_all(&out).ctx(|| format!("creating {}", out.display()))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).ctx(|| format!("creating {}", parent.display()))?;
        }
        let mut o = File::create(&out).ctx(|| format!("creating {}", out.display()))?;
        match other {
            Some(method) => {
                // Hashed when indexed, like 7z and rar files.
                written.0.remove(&Written::key(&out));
                unpack_other(src, method, entry, &mut o, &rel)?
            }
            None => {
                let mut w = HashingWriter::new(io::BufWriter::with_capacity(1 << 16, o));
                io::copy(&mut entry, &mut w).ctx(|| format!("extracting {}", rel))?;
                w.flush().ctx(|| format!("extracting {}", rel))?;
                written.0.insert(Written::key(&out), w.record());
            }
        }
    }
    Ok(())
}

/// Zip compression methods the zip crate is built without, which [`unpack_other`] unpacks.
const OTHER_METHODS: [CompressionMethod; 4] = [
    CompressionMethod::DEFLATE64,
    CompressionMethod::BZIP2,
    CompressionMethod::LZMA,
    CompressionMethod::ZSTD,
];

/// Unpacks a zip entry compressed in a method other than Deflate (7-Zip and WinRAR can make
/// Deflate64, bzip2, LZMA and Zstandard ones), from its raw bytes, checked against its
/// recorded size and CRC.
fn unpack_other<R: Read>(
    src: &Path,
    method: CompressionMethod,
    mut raw: zip::read::ZipFile<'_, R>,
    out: &mut File,
    rel: &RelPath,
) -> Result<()> {
    let bad = |message: String| archive_err(src, format!("{rel}: {message}"));
    if raw.encrypted() {
        return Err(bad("encrypted entries are not supported".into()));
    }
    let (size, crc) = (raw.size(), raw.crc32());
    let mut reader: Box<dyn Read + '_> = match method {
        m if m == CompressionMethod::DEFLATE64 => {
            Box::new(deflate64::Deflate64Decoder::new(io::BufReader::new(raw)))
        }
        m if m == CompressionMethod::BZIP2 => Box::new(bzip2::read::BzDecoder::new(raw)),
        m if m == CompressionMethod::ZSTD => Box::new(
            ruzstd::decoding::StreamingDecoder::new(raw)
                .map_err(|e| bad(format!("Zstandard: {e}")))?,
        ),
        m if m == CompressionMethod::LZMA => {
            // A small header: the LZMA SDK's version (2 bytes), then the properties' size
            // (2) and the properties: a byte for lc/lp/pb and the dictionary size.
            let mut head = [0u8; 4];
            raw.read_exact(&mut head)
                .map_err(|e| bad(format!("LZMA header: {e}")))?;
            let n = usize::from(u16::from_le_bytes([head[2], head[3]]));
            if n < 5 {
                return Err(bad(format!("LZMA properties of {n} bytes")));
            }
            let mut props = vec![0u8; n];
            raw.read_exact(&mut props)
                .map_err(|e| bad(format!("LZMA header: {e}")))?;
            let dict = u32::from_le_bytes([props[1], props[2], props[3], props[4]]);
            Box::new(
                lzma_rust2::LzmaReader::new_with_props(raw, size, props[0], dict, None)
                    .map_err(|e| bad(format!("LZMA: {e}")))?,
            )
        }
        m => return Err(bad(format!("unsupported compression method {m:?}"))),
    };
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut written = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| bad(format!("decompressing: {e}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])
            .ctx(|| format!("extracting {rel}"))?;
        written += n as u64;
    }
    if written != size || hasher.finalize() != crc {
        return Err(bad("damaged: its contents do not match its checksum".into()));
    }
    Ok(())
}

fn unwrap_root(content: &Path, keep: &[String]) -> Result<PathBuf> {
    let entries: Vec<fs::DirEntry> = fs::read_dir(content)
        .ctx(|| format!("reading {}", content.display()))?
        .filter_map(|e| e.ok())
        .collect();
    if let [only] = entries.as_slice() {
        let name = only.file_name().to_string_lossy().into_owned();
        let is_dir = only.file_type().is_ok_and(|t| t.is_dir());
        if is_dir && !keep.iter().any(|k| k.eq_ignore_ascii_case(&name)) {
            return Ok(only.path());
        }
    }
    Ok(content.to_path_buf())
}

/// Every file under `root` with its size and hash: as noted when written, when its size
/// still matches, else read again.
fn index_written(root: &Path, written: &Written) -> Result<BTreeMap<String, FileRecord>> {
    walk_files_with(root, true, written)
}

/// Every file under `root` with its size, and its hash when `hash` is set (left empty
/// otherwise). Symlinks are refused.
fn walk_files(root: &Path, hash: bool) -> Result<BTreeMap<String, FileRecord>> {
    walk_files_with(root, hash, &Written::default())
}

fn walk_files_with(
    root: &Path,
    hash: bool,
    written: &Written,
) -> Result<BTreeMap<String, FileRecord>> {
    let mut files = BTreeMap::new();
    for entry in WalkDir::new(root).follow_links(false) {
        let entry = entry.map_err(|e| {
            StoreError::Io(crate::IoError {
                context: format!("indexing {}", root.display()),
                source: e
                    .into_io_error()
                    .unwrap_or_else(|| io::Error::other("walk error")),
            })
        })?;
        if entry.file_type().is_symlink() {
            return Err(StoreError::Symlink(entry.path().to_path_buf()));
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = RelPath::from_path(entry.path().strip_prefix(root).unwrap_or(entry.path()))?;
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if let Some(r) = written
            .0
            .get(&Written::key(entry.path()))
            .filter(|r| hash && r.size == size)
        {
            files.insert(String::from(rel), r.clone());
            continue;
        }
        let hash = if hash {
            hash_file(entry.path()).ctx(|| format!("hashing {}", entry.path().display()))?
        } else {
            String::new()
        };
        files.insert(String::from(rel), FileRecord { size, hash });
    }
    Ok(files)
}

pub fn load_mod(game: &GameDir, id: &str) -> Result<ModMeta> {
    let p = game.mod_dir(id).join(MOD_META_FILE);
    if !is_valid_id(id) || !p.exists() {
        return Err(StoreError::ModNotFound(id.to_string()));
    }
    read_meta(&p)
}

/// A `mod.toml` as read, with what the file was then: its size and times.
struct MetaRead {
    stamp: Stamp,
    meta: ModMeta,
}

type Stamp = (
    u64,
    Option<std::time::SystemTime>,
    Option<std::time::SystemTime>,
);

/// Mods' metadata as last read, by `mod.toml` path. A mod's file is read again whenever its
/// size or times differ (any change, UMM's or another program's, shows at once); otherwise
/// what was read is used, which spares parsing a large mod's list of files at every look.
static READ: std::sync::Mutex<Option<std::collections::HashMap<PathBuf, MetaRead>>> =
    std::sync::Mutex::new(None);

fn stamp(path: &Path) -> Option<Stamp> {
    let m = fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok(), m.created().ok()))
}

/// A mod's `mod.toml`, read only when it changed since it was last read.
fn read_meta(path: &Path) -> Result<ModMeta> {
    // Taken before reading: a change while it is read leaves a stamp that no longer matches,
    // so the file is read again next time.
    let Some(stamp) = stamp(path) else {
        return read_toml(path);
    };
    let mut cache = READ.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = cache.as_ref().and_then(|c| c.get(path)) {
        if r.stamp == stamp {
            return Ok(r.meta.clone());
        }
    }
    let meta: ModMeta = read_toml(path)?;
    cache.get_or_insert_with(Default::default).insert(
        path.to_path_buf(),
        MetaRead {
            stamp,
            meta: meta.clone(),
        },
    );
    Ok(meta)
}

/// Forgets what was read of a file UMM is about to write.
pub(crate) fn forget_read(path: &Path) {
    let mut cache = READ.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = cache.as_mut() {
        c.remove(path);
    }
}

/// Sets or clears a mod's placement, after checking it against the mod's files. Only the
/// metadata changes; the files stay as they are.
pub fn set_placement(game: &GameDir, id: &str, placement: Option<Placement>) -> Result<ModMeta> {
    let mut meta = load_mod(game, id)?;
    meta.placement = match placement {
        Some(p) => Some(
            p.checked(meta.files.keys().map(String::as_str))
                .map_err(StoreError::Placement)?,
        ),
        None => None,
    };
    write_toml(&game.mod_dir(id).join(MOD_META_FILE), &meta)?;
    Ok(meta)
}

/// Sets the mods a mod needs, as its site lists them. Only the metadata changes.
pub fn set_requires(
    game: &GameDir,
    id: &str,
    requires: Option<Vec<Requirement>>,
) -> Result<ModMeta> {
    let mut meta = load_mod(game, id)?;
    meta.requires = requires;
    write_toml(&game.mod_dir(id).join(MOD_META_FILE), &meta)?;
    Ok(meta)
}

/// Names a mod as its own files do (a Left 4 Dead 2 addon's title), with their version when
/// they give one.
pub fn set_title(game: &GameDir, id: &str, name: &str, version: Option<&str>) -> Result<ModMeta> {
    let mut meta = load_mod(game, id)?;
    meta.name = name.to_string();
    if let Some(v) = version {
        meta.version = Some(v.to_string());
    }
    write_toml(&game.mod_dir(id).join(MOD_META_FILE), &meta)?;
    Ok(meta)
}

/// Names and describes a mod as the user says; `None` (or blank) clears its description. A new
/// name marks it renamed, so that an import over it keeps the name. Only the metadata changes.
pub fn set_info(
    game: &GameDir,
    id: &str,
    name: &str,
    description: Option<&str>,
) -> Result<ModMeta> {
    let mut meta = load_mod(game, id)?;
    let name = name.trim();
    if name.is_empty() {
        return Err(StoreError::InvalidId(name.to_string()));
    }
    if name != meta.name {
        meta.name = name.to_string();
        meta.renamed = true;
    }
    meta.description = description
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_string);
    write_toml(&game.mod_dir(id).join(MOD_META_FILE), &meta)?;
    Ok(meta)
}

/// Sets the protected game files a mod may replace (paths in the game folder), each once.
pub fn set_replaces(game: &GameDir, id: &str, replaces: &[String]) -> Result<ModMeta> {
    let mut meta = load_mod(game, id)?;
    let mut paths: Vec<String> = Vec::new();
    for r in replaces {
        let p = RelPath::parse(r)?;
        if p.is_root() {
            return Err(StoreError::Placement("the game folder itself".into()));
        }
        let p = p.to_string();
        if !paths.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
            paths.push(p);
        }
    }
    paths.sort_by_key(|p| p.to_ascii_lowercase());
    meta.replaces = paths;
    write_toml(&game.mod_dir(id).join(MOD_META_FILE), &meta)?;
    Ok(meta)
}

/// Sets or clears a mod's FOMOD installer record. Every file it names must be one of the
/// mod's own.
pub fn set_fomod(game: &GameDir, id: &str, fomod: Option<FomodMeta>) -> Result<ModMeta> {
    let mut meta = load_mod(game, id)?;
    if let Some(f) = &fomod {
        for file in &f.files {
            if !meta.files.contains_key(&file.source) {
                return Err(StoreError::Placement(format!(
                    "the installer names \"{}\", which the mod does not have",
                    file.source
                )));
            }
            RelPath::parse(&file.destination)?;
        }
    }
    meta.fomod = fomod;
    write_toml(&game.mod_dir(id).join(MOD_META_FILE), &meta)?;
    Ok(meta)
}

/// Every complete mod in the store. Folders without `mod.toml` (an interrupted import) are
/// skipped; `umm doctor` reports them.
pub fn list_mods(game: &GameDir) -> Result<Vec<ModMeta>> {
    let Ok(rd) = fs::read_dir(game.mods_dir()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path().join(MOD_META_FILE);
        if p.is_file() {
            out.push(read_meta(&p)?);
            seen.insert(p);
        }
    }
    // What was read of mods no longer there is let go.
    let dir = game.mods_dir();
    if let Some(c) = READ.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        c.retain(|p, _| !p.starts_with(&dir) || seen.contains(p));
    }
    out.sort_by(|a: &ModMeta, b| a.id.cmp(&b.id));
    Ok(out)
}

/// How closely [`verify_mod`] looks at a stored mod's files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verify {
    /// Each file there, at its recorded size: quick, and enough to catch a missing, extra or
    /// truncated file.
    Sizes,
    /// Each file's contents against its recorded hash: reads every byte of every file.
    Contents,
}

/// Compares a stored mod with what was recorded when it was imported.
pub fn verify_mod(game: &GameDir, meta: &ModMeta, how: Verify) -> Result<Vec<FileIssue>> {
    let root = game.mod_files_dir(&meta.id);
    let mut issues = Vec::new();
    let on_disk = if root.is_dir() {
        walk_files(&root, how == Verify::Contents)?
    } else {
        BTreeMap::new()
    };
    for (path, rec) in &meta.files {
        let changed = |r: &FileRecord| match how {
            Verify::Sizes => r.size != rec.size,
            Verify::Contents => r != rec,
        };
        match on_disk.get(path) {
            None => issues.push(FileIssue::Missing(path.clone())),
            Some(r) if changed(r) => issues.push(FileIssue::Changed(path.clone())),
            _ => {}
        }
    }
    for path in on_disk.keys() {
        if !meta.files.contains_key(path) {
            issues.push(FileIssue::Extra(path.clone()));
        }
    }
    Ok(issues)
}

/// Deletes a mod from the store. Only called on an explicit user request.
pub fn remove_mod(game: &GameDir, id: &str) -> Result<()> {
    if !is_valid_id(id) || !game.mod_dir(id).exists() {
        return Err(StoreError::ModNotFound(id.to_string()));
    }
    let p = game.mod_dir(id);
    fs::remove_dir_all(&p).ctx(|| format!("removing {}", p.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DataDir;
    use std::io::Write;

    fn game() -> (tempfile::TempDir, GameDir) {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path().join("data")).unwrap();
        let g = data.game("g");
        (tmp, g)
    }

    /// A folder UMM laid out for an import is moved into the store, not copied.
    #[test]
    fn a_staged_folder_is_moved_into_the_store() {
        let (tmp, g) = game();
        let src = tmp.path().join("staged");
        fs::create_dir_all(src.join("BepInEx/plugins")).unwrap();
        fs::write(src.join("BepInEx/plugins/a.dll"), "a").unwrap();
        let meta = import_mod(
            &g,
            &src,
            &ImportOptions {
                id: Some("moved".into()),
                move_source: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            meta.files.keys().collect::<Vec<_>>(),
            ["BepInEx/plugins/a.dll"]
        );
        assert!(g
            .mod_files_dir("moved")
            .join("BepInEx/plugins/a.dll")
            .is_file());
        assert!(!src.join("BepInEx").exists(), "moved, not copied");
    }

    /// Mods' metadata is kept as read, but any change to the store shows at once, made by
    /// another program too: a mod's file edited, a mod's folder removed, one added.
    #[test]
    fn the_mod_list_follows_changes_made_outside_umm() {
        let (tmp, g) = game();
        let src = tmp.path().join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), "a").unwrap();
        let opts = |id: &str| ImportOptions {
            id: Some(id.into()),
            ..Default::default()
        };
        import_mod(&g, &src, &opts("one")).unwrap();
        import_mod(&g, &src, &opts("two")).unwrap();
        let names = |g: &GameDir| -> Vec<String> {
            list_mods(g).unwrap().into_iter().map(|m| m.name).collect()
        };
        let before = names(&g);
        assert_eq!(before.len(), 2);
        // Read twice, the same.
        assert_eq!(names(&g), before);

        // Its file edited by hand (same size, so only its time tells).
        let file = g.mod_dir("one").join(MOD_META_FILE);
        let text = fs::read_to_string(&file).unwrap();
        let name = load_mod(&g, "one").unwrap().name;
        let renamed: String = name.chars().rev().collect();
        assert_ne!(renamed, name);
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(
            &file,
            text.replace(&format!("\"{name}\""), &format!("\"{renamed}\"")),
        )
        .unwrap();
        assert_eq!(load_mod(&g, "one").unwrap().name, renamed);
        assert!(names(&g).contains(&renamed));

        // A folder removed, and one copied in.
        fs::remove_dir_all(g.mod_dir("two")).unwrap();
        assert_eq!(list_mods(&g).unwrap().len(), 1);
        fs::create_dir_all(g.mod_dir("three")).unwrap();
        fs::write(
            g.mod_dir("three").join(MOD_META_FILE),
            text.replace("id = \"one\"", "id = \"three\""),
        )
        .unwrap();
        let ids: Vec<String> = list_mods(&g).unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["one", "three"]);
    }

    #[test]
    fn the_data_folder_names_its_format_and_a_newer_one_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("data");
        DataDir::open(&root).unwrap();
        let marker = root.join(crate::FORMAT_FILE);
        assert_eq!(
            fs::read_to_string(&marker).unwrap().trim(),
            format!("format = {}", crate::DATA_FORMAT)
        );
        fs::write(&marker, "format = 999\n").unwrap();
        assert!(matches!(
            DataDir::open(&root),
            Err(StoreError::NewerFormat { found: 999 })
        ));
        assert_eq!(
            fs::read_to_string(&marker).unwrap(),
            "format = 999\n",
            "left as it was"
        );
    }

    fn seven_zip(path: &Path, entries: &[(&str, &str)]) {
        let mut w = sevenz_rust2::ArchiveWriter::create(path).unwrap();
        for (name, body) in entries {
            w.push_archive_entry(
                sevenz_rust2::ArchiveEntry::new_file(name),
                Some(body.as_bytes()),
            )
            .unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn imports_7z_and_rar_archives() {
        let (tmp, g) = game();
        let src = tmp.path().join("Glow 1.2.7z");
        seven_zip(
            &src,
            &[("Glow/plugins/glow.dll", "dll"), ("Glow/readme.txt", "hi")],
        );
        let meta = import_mod(
            &g,
            &src,
            &ImportOptions {
                unwrap: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(meta.id, "glow-1-2");
        assert_eq!(
            meta.files.keys().collect::<Vec<_>>(),
            ["plugins/glow.dll", "readme.txt"]
        );
        assert!(verify_mod(&g, &meta, Verify::Contents).unwrap().is_empty());

        // A small archive from the unrar crate's own tests: one file, VERSION.
        let rar = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/version.rar");
        let meta = import_mod(&g, &rar, &ImportOptions::default()).unwrap();
        assert_eq!(meta.files.keys().collect::<Vec<_>>(), ["VERSION"]);
    }

    /// A zip of `(name, method, compressed bytes, contents)` entries, written by hand: the zip
    /// crate, built for Deflate only, cannot write the other methods.
    fn raw_zip(path: &Path, entries: &[(&str, u16, Vec<u8>, &[u8])]) {
        let (mut body, mut central) = (Vec::new(), Vec::new());
        for (name, method, data, plain) in entries {
            let crc = crc32fast::hash(plain);
            let offset = body.len() as u32;
            let fields = |v: &mut Vec<u8>| {
                v.extend(20u16.to_le_bytes()); // version needed
                v.extend(0u16.to_le_bytes()); // flags
                v.extend(method.to_le_bytes());
                v.extend(0u32.to_le_bytes()); // time, date
                v.extend(crc.to_le_bytes());
                v.extend((data.len() as u32).to_le_bytes());
                v.extend((plain.len() as u32).to_le_bytes());
                v.extend((name.len() as u16).to_le_bytes());
                v.extend(0u16.to_le_bytes()); // extra
            };
            body.extend(0x04034b50u32.to_le_bytes());
            fields(&mut body);
            body.extend(name.as_bytes());
            body.extend(data);
            central.extend(0x02014b50u32.to_le_bytes());
            central.extend(20u16.to_le_bytes()); // made by
            fields(&mut central);
            central.extend([0u8; 10]); // comment, disk, attributes
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let (cd_offset, cd_size, n) = (
            body.len() as u32,
            central.len() as u32,
            entries.len() as u16,
        );
        body.extend(central);
        body.extend(0x06054b50u32.to_le_bytes());
        body.extend([0u8; 4]);
        body.extend(n.to_le_bytes());
        body.extend(n.to_le_bytes());
        body.extend(cd_size.to_le_bytes());
        body.extend(cd_offset.to_le_bytes());
        body.extend(0u16.to_le_bytes());
        fs::write(path, body).unwrap();
    }

    #[test]
    fn zips_in_other_compression_methods_are_unpacked_and_checked() {
        let (tmp, g) = game();
        let text: &[u8] = b"Deflate64, bzip2, LZMA and Zstandard, as 7-Zip makes them.";
        // Deflate64: one stored block, the same as in Deflate.
        let mut d64 = vec![1u8];
        d64.extend((text.len() as u16).to_le_bytes());
        d64.extend((!(text.len() as u16)).to_le_bytes());
        d64.extend(text);
        let bz = {
            let mut w = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
            w.write_all(text).unwrap();
            w.finish().unwrap()
        };
        let lzma = {
            let opts = lzma_rust2::LzmaOptions::with_preset(6);
            let mut w = lzma_rust2::LzmaWriter::new_no_header(Vec::new(), &opts, true).unwrap();
            let props = w.props();
            w.write_all(text).unwrap();
            let stream = w.finish().unwrap();
            let mut v = vec![9, 20, 5, 0, props];
            v.extend(opts.dict_size.to_le_bytes());
            v.extend(stream);
            v
        };
        // Zstandard: a frame of one raw block.
        let mut zst = vec![0x28, 0xB5, 0x2F, 0xFD, 0x20, text.len() as u8];
        let block = 1u32 | ((text.len() as u32) << 3);
        zst.extend(&block.to_le_bytes()[..3]);
        zst.extend(text);

        let src = tmp.path().join("methods.zip");
        raw_zip(
            &src,
            &[
                ("d64.txt", 9, d64.clone(), text),
                ("bz.txt", 12, bz, text),
                ("lzma.txt", 14, lzma, text),
                ("zst.txt", 93, zst, text),
            ],
        );
        let meta = import_mod(&g, &src, &ImportOptions::default()).unwrap();
        for f in ["d64.txt", "bz.txt", "lzma.txt", "zst.txt"] {
            assert_eq!(
                fs::read(g.mod_files_dir(&meta.id).join(f)).unwrap(),
                text,
                "{f}"
            );
        }

        // A damaged entry is refused, not imported half-right.
        let mut wrong = d64;
        *wrong.last_mut().unwrap() ^= 1;
        let src = tmp.path().join("damaged.zip");
        raw_zip(&src, &[("d64.txt", 9, wrong, text)]);
        let err = import_mod(&g, &src, &ImportOptions::default()).unwrap_err();
        assert!(err.to_string().contains("checksum"), "{err}");
    }

    #[test]
    fn archive_entries_outside_the_mod_are_refused() {
        let (tmp, g) = game();
        let src = tmp.path().join("evil.7z");
        seven_zip(&src, &[("../evil.dll", "x")]);
        assert!(matches!(
            import_mod(&g, &src, &ImportOptions::default()),
            Err(StoreError::UnsafeEntry(_))
        ));
        assert!(!tmp.path().join("evil.dll").exists());
        assert!(list_mods(&g).unwrap().is_empty());
    }

    #[test]
    fn imports_folder_and_unwraps_wrapper() {
        let (tmp, g) = game();
        let src = tmp.path().join("Cool Mod 1.0");
        fs::create_dir_all(src.join("Cool Mod 1.0/plugins")).unwrap();
        fs::write(src.join("Cool Mod 1.0/plugins/a.dll"), b"a").unwrap();
        let meta = import_mod(
            &g,
            &src,
            &ImportOptions {
                unwrap: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(meta.id, "cool-mod-1-0");
        assert_eq!(meta.files.keys().collect::<Vec<_>>(), ["plugins/a.dll"]);
        assert!(verify_mod(&g, &meta, Verify::Contents).unwrap().is_empty());
        assert!(matches!(
            import_mod(&g, &src, &ImportOptions::default()),
            Err(StoreError::ModExists(_))
        ));
    }

    #[test]
    fn keeps_content_folder_and_detects_changes() {
        let (tmp, g) = game();
        let src = tmp.path().join("pack");
        fs::create_dir_all(src.join("BepInEx/core")).unwrap();
        fs::write(src.join("BepInEx/core/x.dll"), b"x").unwrap();
        let opts = ImportOptions {
            unwrap: true,
            keep_top_dirs: vec!["bepinex".into()],
            ..Default::default()
        };
        let meta = import_mod(&g, &src, &opts).unwrap();
        assert!(meta.files.contains_key("BepInEx/core/x.dll"));
        let changed = [FileIssue::Changed("BepInEx/core/x.dll".into())];
        let dll = g.mod_files_dir("pack").join("BepInEx/core/x.dll");
        // The same size: only the contents tell.
        fs::write(&dll, b"y").unwrap();
        assert!(verify_mod(&g, &meta, Verify::Sizes).unwrap().is_empty());
        assert_eq!(verify_mod(&g, &meta, Verify::Contents).unwrap(), changed);
        fs::write(&dll, b"tampered").unwrap();
        assert_eq!(verify_mod(&g, &meta, Verify::Sizes).unwrap(), changed);
        // Gone, or added.
        fs::remove_file(&dll).unwrap();
        fs::write(dll.with_file_name("extra.dll"), b"e").unwrap();
        assert_eq!(
            verify_mod(&g, &meta, Verify::Sizes).unwrap(),
            [
                FileIssue::Missing("BepInEx/core/x.dll".into()),
                FileIssue::Extra("BepInEx/core/extra.dll".into())
            ]
        );
    }

    #[test]
    fn imports_zip_and_rejects_empty() {
        let (tmp, g) = game();
        let zpath = tmp.path().join("z.zip");
        {
            let mut z = zip::ZipWriter::new(File::create(&zpath).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("data/readme.txt", o).unwrap();
            z.write_all(b"hi").unwrap();
            z.finish().unwrap();
        }
        let meta = import_mod(&g, &zpath, &ImportOptions::default()).unwrap();
        assert_eq!(meta.files.keys().collect::<Vec<_>>(), ["data/readme.txt"]);

        let empty = tmp.path().join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(matches!(
            import_mod(&g, &empty, &ImportOptions::default()),
            Err(StoreError::EmptyMod)
        ));
        assert!(!g.mod_dir("empty").exists());
    }

    /// Hashes taken as files are unpacked or copied are those of the stored files, a later
    /// entry differing only in case (one file on Windows) included.
    #[test]
    fn hashes_taken_while_writing_match_the_files() {
        let (tmp, g) = game();
        let zpath = tmp.path().join("z.zip");
        {
            let mut z = zip::ZipWriter::new(File::create(&zpath).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            for (name, body) in [
                ("m/a.txt", &b"one"[..]),
                ("m/sub/b.bin", &[7u8; 200_000][..]),
                ("m/A.TXT", &b"two, longer"[..]),
            ] {
                z.start_file(name, o).unwrap();
                z.write_all(body).unwrap();
            }
            z.finish().unwrap();
        }
        let from_zip = import_mod(
            &g,
            &zpath,
            &ImportOptions {
                id: Some("z".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let src = tmp.path().join("folder");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), "one").unwrap();
        fs::write(src.join("sub/b.bin"), [7u8; 200_000]).unwrap();
        let from_folder = import_mod(
            &g,
            &src,
            &ImportOptions {
                id: Some("f".into()),
                ..Default::default()
            },
        )
        .unwrap();
        for meta in [&from_zip, &from_folder] {
            assert!(!meta.files.is_empty());
            assert!(verify_mod(&g, meta, Verify::Contents).unwrap().is_empty());
            for (f, r) in &meta.files {
                let on_disk = RelPath::parse(f)
                    .unwrap()
                    .to_path(&g.mod_files_dir(&meta.id));
                assert_eq!(r.hash, fsutil::hash_file(&on_disk).unwrap(), "{f}");
            }
        }
    }
}

#[cfg(test)]
mod sniff_tests {
    use super::*;

    #[test]
    fn names_an_archive_saved_without_its_extension() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.start_file("a.esp", zip::write::SimpleFileOptions::default())
            .unwrap();
        fs::write(d.join("92ceb69f.txt"), w.finish().unwrap().into_inner()).unwrap();
        let named = name_archive(&d.join("92ceb69f.txt"));
        assert_eq!(named, d.join("92ceb69f.zip"));
        assert!(named.is_file() && !d.join("92ceb69f.txt").exists());
        fs::write(d.join("x.txt"), [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C, 0, 4]).unwrap();
        assert_eq!(name_archive(&d.join("x.txt")), d.join("x.7z"));
        fs::write(d.join("notes.txt"), "hello").unwrap();
        assert_eq!(name_archive(&d.join("notes.txt")), d.join("notes.txt"));
    }

    /// An update while Explorer shows one of the mod's folders: Windows refuses to rename the
    /// mod's folders then, so they are moved file by file, and the update goes through with the
    /// replaced version kept.
    #[cfg(windows)]
    #[test]
    fn updates_a_mod_explorer_has_open() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let g = crate::DataDir::open(tmp.path().join("data"))
            .unwrap()
            .game("g");
        let v1 = tmp.path().join("v1");
        fs::create_dir_all(v1.join("BepInEx/plugins/Some")).unwrap();
        fs::write(v1.join("BepInEx/plugins/Some/a.dll"), "1.0").unwrap();
        let opts = |v: &str| ImportOptions {
            id: Some("some".into()),
            version: Some(v.into()),
            replace: true,
            keep_replaced: true,
            ..ImportOptions::default()
        };
        import_mod(&g, &v1, &opts("1.0")).unwrap();
        let shown = g.mod_files_dir("some").join("BepInEx/plugins/Some");
        let _explorer = fs::OpenOptions::new()
            .access_mode(0x1)
            .share_mode(0x7)
            .custom_flags(0x0200_0000)
            .open(&shown)
            .unwrap();

        let v2 = tmp.path().join("v2");
        fs::create_dir_all(v2.join("BepInEx/plugins/Some")).unwrap();
        fs::write(v2.join("BepInEx/plugins/Some/a.dll"), "2.0").unwrap();
        let meta = import_mod(&g, &v2, &opts("2.0")).unwrap();
        assert_eq!(meta.version.as_deref(), Some("2.0"));
        let dll = |d: PathBuf| fs::read_to_string(d.join("BepInEx/plugins/Some/a.dll")).unwrap();
        assert_eq!(dll(g.mod_files_dir("some")), "2.0");
        assert_eq!(dll(g.mod_dir("some").join("versions/1.0/files")), "1.0");
    }
}
