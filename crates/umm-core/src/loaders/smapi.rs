//! SMAPI: imported as a mod (its installer from Nexus Mods, or its files as installed), put in
//! the game folder at deploy as its installer would, and started in place of the game's exe,
//! with the profile's mods in the runtime folder.

use super::{Injection, LoaderIntegration, RuntimePaths, Started};
use crate::{CoreError, Result, Session};
use std::path::Path;
use umm_deploy::{Plan, PlannedFile};
use umm_gamedef::loaders::smapi::Smapi;
use umm_gamedef::{
    CompiledDef, RelPath, SMAPI_BUNDLES, SMAPI_DEPS, SMAPI_DLL, SMAPI_EXE, SMAPI_MODS_DIR,
    SMAPI_MODS_FLAG, SMAPI_UNIX_EXE, STARDEW_DEPS,
};
use umm_store::fsutil::{hash_file, write_atomic, IoCtx};
use walkdir::WalkDir;

/// UMM's copies of SMAPI's installed files (its bundle unpacked, by the bundle's hash) and of
/// the game's `.deps.json`, in the game's generated folder.
const GENERATED: &str = "smapi";

/// SMAPI as a profile has it: its exe, in the game folder.
pub(crate) struct SmapiStart {
    pub exe: RelPath,
}

/// The system the game's exe is for: SMAPI's installer has a bundle for each.
fn system(def: &CompiledDef) -> &'static str {
    let windows = def
        .def
        .launch
        .as_ref()
        .is_none_or(|l| l.exe.to_lowercase().ends_with(".exe"));
    if windows {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

fn missing() -> CoreError {
    CoreError::Invalid(
        "the profile has no SMAPI; download it from Nexus Mods (Stardew Valley mod 2400) or smapi.io and add it as a mod".into(),
    )
}

impl LoaderIntegration for Smapi {
    fn prepare(
        &self,
        s: &Session,
        def: &CompiledDef,
        plan: &mut Plan,
        root: &Path,
    ) -> Result<Injection> {
        let system = system(def);
        let out = s.data.game(&def.def.id).generated_dir().join(GENERATED);
        let bundle = SMAPI_BUNDLES
            .iter()
            .find(|(sys, _)| *sys == system)
            .map(|(_, b)| b.to_lowercase())
            .expect("a bundle for each system");
        let installer = plan
            .files
            .iter()
            .find(|f| f.target.key().ends_with(&bundle))
            .cloned();
        let installed = plan
            .files
            .iter()
            .find(|f| {
                f.target
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case(SMAPI_DLL))
            })
            .cloned();
        let files = match (installer, installed) {
            (Some(dat), _) => unpack(&dat, &out)?,
            // Installed files, imported as they were in the game folder: their folder is the
            // game folder's.
            (None, Some(dll)) => {
                let base = dll
                    .target
                    .parent()
                    .filter(|p| !p.is_root())
                    .map(|p| format!("{}/", p.key()));
                plan.files
                    .iter()
                    .filter(|f| f.owner == dll.owner)
                    .filter_map(|f| {
                        let rel = match &base {
                            Some(b) => f
                                .target
                                .as_str()
                                .get(b.len()..)
                                .filter(|_| f.target.key().starts_with(b))?,
                            None => f.target.as_str(),
                        };
                        Some(PlannedFile {
                            target: RelPath::parse(rel).ok()?,
                            ..f.clone()
                        })
                    })
                    .collect()
            }
            (None, None) => return Err(missing()),
        };
        let owner = files.first().map(|f| f.owner.clone()).ok_or_else(missing)?;
        // SMAPI's mod's own files (its installer, or as imported) give way to what it installs.
        plan.files.retain(|f| f.owner != owner);
        for f in files {
            plan.files.retain(|p| p.target.key() != f.target.key());
            plan.files.push(f);
        }
        // Its installer copies the game's `.deps.json` as SMAPI's, which resolves the game's
        // native DLLs.
        let deps = root.join(STARDEW_DEPS);
        if deps.is_file() {
            let src = out.join("deps").join(SMAPI_DEPS);
            let body = std::fs::read(&deps).ctx(|| format!("reading {}", deps.display()))?;
            write_atomic(&src, &body).ctx(|| format!("writing {}", src.display()))?;
            let target = RelPath::parse(SMAPI_DEPS)?;
            plan.files.retain(|p| p.target.key() != target.key());
            plan.files.push(PlannedFile {
                target,
                hash: hash_file(&src).ctx(|| format!("hashing {}", src.display()))?,
                size: body.len() as u64,
                source: src,
                owner,
                writable: false,
            });
        }
        plan.files.sort_by_key(|f| f.target.key());

        let exe = if system == "windows" {
            SMAPI_EXE
        } else {
            SMAPI_UNIX_EXE
        };
        let exe = RelPath::parse(exe)?;
        if !plan.files.iter().any(|f| f.target.key() == exe.key()) {
            return Err(CoreError::Invalid(format!(
                "the profile's SMAPI has no {exe}; reinstall it from its installer"
            )));
        }
        Ok(Box::new(SmapiStart { exe }))
    }
}

/// SMAPI's files from its installer's bundle (`dat`, a zip), unpacked once into `out`: what
/// its installer copies into the game folder, its bundled mods in `Mods/`.
fn unpack(dat: &PlannedFile, out: &Path) -> Result<Vec<PlannedFile>> {
    // `b3:<hex>`: the hex alone names the folder.
    let name = dat.hash.rsplit(':').next().unwrap_or(&dat.hash);
    let dir = out.join(name);
    if !dir.is_dir() {
        let tmp = out.join(format!("{name}.part"));
        if tmp.exists() {
            std::fs::remove_dir_all(&tmp).ctx(|| format!("removing {}", tmp.display()))?;
        }
        umm_store::extract_zip(&dat.source, &tmp)?;
        std::fs::rename(&tmp, &dir).ctx(|| format!("moving {}", tmp.display()))?;
    }
    let mut files = Vec::new();
    for entry in WalkDir::new(&dir).follow_links(false) {
        let entry = entry
            .map_err(std::io::Error::from)
            .ctx(|| format!("reading {}", dir.display()))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = RelPath::from_path(entry.path().strip_prefix(&dir).unwrap_or(entry.path()))?;
        // What its installer leaves out: a macOS link, and the Linux launcher it swaps in for
        // the game's (UMM starts SMAPI itself).
        let first = rel.first().unwrap_or_default();
        if first == "mcs" || rel.as_str() == "unix-launcher.sh" {
            continue;
        }
        let path = entry.path().to_path_buf();
        files.push(PlannedFile {
            hash: hash_file(&path).ctx(|| format!("hashing {}", path.display()))?,
            size: entry.metadata().map(|m| m.len()).unwrap_or(0),
            source: path,
            owner: dat.owner.clone(),
            writable: false,
            target: rel,
        });
    }
    Ok(files)
}

impl Started for SmapiStart {
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>> {
        Ok(vec![SMAPI_MODS_FLAG.to_string(), rt.path(SMAPI_MODS_DIR)])
    }

    fn program(&self) -> Option<RelPath> {
        Some(self.exe.clone())
    }
}
