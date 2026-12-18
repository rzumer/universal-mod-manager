//! Lays a Thunderstore package's zip out relative to the game folder, the way r2modman does,
//! so the stored mod deploys without further install rules.
//!
//! - A mod loader package (the BepInEx pack): the contents of its root folder
//!   (`BepInExPack/`) go to the game folder as they are.
//! - Any other package: a folder named like a route's last part (`plugins`, `config`, ...)
//!   goes to that route; other folders are looked into; a loose file goes to the route whose
//!   extension it has (longest match), else to the default route. `subdir` routes put the
//!   package's files under `<route>/<Owner-Name>/`.

use crate::thunderstore::ecosystem::{InstallRule, ModloaderPackage, R2modmanGame, TrackingMethod};
use crate::thunderstore::{io_err, Result, SourceError};
use crate::Site;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read, Seek};
use std::path::Path;
use umm_gamedef::RelPath;
use zip::ZipArchive;

/// What a planned file holds: an entry of the package's zip (by its index), the whole zip
/// (a game that loads packages as zips), or bytes read already (the manifest). Files are
/// unpacked only when written, one at a time, so a package is never held in memory whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Entry(usize),
    Zip,
    Bytes(Vec<u8>),
}

impl Body {
    /// Its bytes, when read already.
    fn bytes(&self) -> Option<&[u8]> {
        match self {
            Body::Bytes(b) => Some(b),
            _ => None,
        }
    }
}

/// A package's files by their path, as planned.
pub type Files = BTreeMap<String, Body>;

/// The error for a zip UMM cannot read.
fn bad_zip(m: String) -> SourceError {
    SourceError::Data {
        site: Site::Thunderstore,
        what: "package zip".into(),
        message: m,
    }
}

/// Opens a package's zip, from a file or bytes.
pub fn open<R: Read + Seek>(r: R) -> Result<ZipArchive<R>> {
    ZipArchive::new(r).map_err(|e| bad_zip(e.to_string()))
}

/// How much its files take once unpacked, as the zip says; `None` when it does not.
pub fn unpacked_size<R: Read + Seek>(zip: &ZipArchive<R>) -> Option<u64> {
    zip.decompressed_size()
        .map(|n| u64::try_from(n).unwrap_or(u64::MAX))
}

/// Files every package has at its root, which never go to the game.
const PACKAGE_FILES: &[&str] = &["manifest.json", "readme.md", "changelog.md", "icon.png"];

/// A package's `manifest.json`.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version_number: String,
    #[serde(default)]
    pub website_url: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone)]
struct Route {
    path: String,
    last: String,
    extensions: Vec<String>,
    tracking: TrackingMethod,
    default: bool,
}

fn flatten(rules: &[InstallRule], prefix: &str, out: &mut Vec<Route>) {
    for r in rules {
        let path = if prefix.is_empty() {
            r.route.trim_matches('/').to_string()
        } else {
            format!("{prefix}/{}", r.route.trim_matches('/'))
        };
        out.push(Route {
            last: path.rsplit('/').next().unwrap_or(&path).to_lowercase(),
            path: path.clone(),
            extensions: r
                .default_file_extensions
                .iter()
                .map(|e| e.to_lowercase())
                .collect(),
            tracking: r.tracking_method,
            default: r.is_default_location,
        });
        flatten(&r.sub_routes, &path, out);
    }
}

/// The zip's files by their path inside it, `/`-separated, unsafe paths refused. Only the
/// manifest at its root is read.
fn entries<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<Files> {
    let mut files = BTreeMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| bad_zip(e.to_string()))?;
        if f.is_dir() {
            continue;
        }
        let name = f
            .name()
            .map_err(|e| bad_zip(e.to_string()))?
            .replace('\\', "/");
        let rel = RelPath::parse(&name).map_err(|e| bad_zip(format!("{name}: {e}")))?;
        let body = if rel.as_str().eq_ignore_ascii_case("manifest.json") {
            let mut buf = Vec::with_capacity(f.size() as usize);
            f.read_to_end(&mut buf)
                .map_err(|e| bad_zip(e.to_string()))?;
            Body::Bytes(buf)
        } else {
            Body::Entry(i)
        };
        files.insert(rel.as_str().to_string(), body);
    }
    Ok(files)
}

/// Each of the zip's entries named in `want` (by its path as [`entries`] gives it), read.
fn read_entries<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    want: impl Fn(&str) -> bool,
) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut out = BTreeMap::new();
    for (path, body) in entries(zip)? {
        if !want(&path) {
            continue;
        }
        let bytes = match body {
            Body::Bytes(b) => b,
            Body::Entry(i) => {
                let mut f = zip.by_index(i).map_err(|e| bad_zip(e.to_string()))?;
                let mut buf = Vec::with_capacity(f.size() as usize);
                f.read_to_end(&mut buf)
                    .map_err(|e| bad_zip(e.to_string()))?;
                buf
            }
            Body::Zip => continue,
        };
        out.insert(path, bytes);
    }
    Ok(out)
}

/// The manifest at the zip's root, if any.
pub fn manifest(zip: &[u8]) -> Result<Option<Manifest>> {
    manifest_from(Cursor::new(zip))
}

/// The manifest at the root of the zip `zip` reads, if any: only that file is unpacked.
pub fn manifest_from(zip: impl Read + Seek) -> Result<Option<Manifest>> {
    manifest_in(&mut open(zip)?)
}

/// The manifest at the root of an open zip, if any: only that file is unpacked.
pub fn manifest_in<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<Option<Manifest>> {
    let mut body = None;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| bad_zip(e.to_string()))?;
        let name = f.name().map_err(|e| bad_zip(e.to_string()))?;
        if !f.is_dir() && name.eq_ignore_ascii_case("manifest.json") {
            let mut buf = Vec::with_capacity(f.size() as usize);
            f.read_to_end(&mut buf)
                .map_err(|e| bad_zip(e.to_string()))?;
            body = Some(buf);
            break;
        }
    }
    let Some(body) = body else {
        return Ok(None);
    };
    // Some manifests start with a byte-order mark.
    let text = String::from_utf8_lossy(&body);
    let text = text.trim_start_matches('\u{feff}');
    serde_json::from_str(text)
        .map(Some)
        .map_err(|e| SourceError::Data {
            site: Site::Thunderstore,
            what: "manifest.json".into(),
            message: e.to_string(),
        })
}

/// The package's own files at the zip's root (`manifest.json`, `icon.png`, `README.md`,
/// `CHANGELOG.md`), by their names in the zip. Stored beside the mod for the interface.
pub fn package_files<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<BTreeMap<String, Vec<u8>>> {
    read_entries(zip, |k| {
        !k.contains('/') && PACKAGE_FILES.contains(&k.to_lowercase().as_str())
    })
}

/// Where each file of the package goes, relative to the game folder.
pub fn plan<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    full_name: &str,
    game: &R2modmanGame,
    loader: Option<&ModloaderPackage>,
) -> Result<Files> {
    let files = entries(zip)?;
    let rules = &game.install_rules;
    let mut out = BTreeMap::new();

    if loader.is_some_and(|l| l.loader == umm_gamedef::SHIMLOADER_KIND) {
        return shimloader_pack(files, full_name, &game.data_folder_name);
    }
    if let Some(l) = loader.filter(|l| umm_gamedef::is_melonloader(&l.loader)) {
        let recursive = l.loader == umm_gamedef::RECURSIVE_MELONLOADER_KIND;
        return melonloader_pack(files, full_name, recursive);
    }
    if game.package_loader == umm_gamedef::RECURSIVE_MELONLOADER_KIND && loader.is_none() {
        return recursive_melonloader_mod(files, full_name);
    }
    if loader.is_some_and(|l| l.loader == umm_gamedef::LOVELY_KIND) {
        return lovely_pack(files, full_name);
    }
    if game.package_loader == umm_gamedef::LOVELY_KIND && loader.is_none() {
        return lovely_mod(files, full_name);
    }
    if let Some(l) = loader.filter(|l| l.loader == umm_gamedef::RIVET_KIND) {
        return rivet_pack(files, full_name, &l.root_folder);
    }
    if game.package_loader == umm_gamedef::RIVET_KIND && loader.is_none() {
        return Ok(files
            .into_iter()
            .map(|(path, body)| {
                (
                    format!("{}/{full_name}/{path}", umm_gamedef::RIVET_MODS_DIR),
                    body,
                )
            })
            .collect());
    }
    if let Some(l) = loader.filter(|l| l.loader == umm_gamedef::MIO_KIND) {
        return mio_pack(files, full_name, &l.root_folder);
    }
    if game.package_loader == umm_gamedef::MIO_KIND && loader.is_none() {
        return mio_mod(files, full_name);
    }
    if loader.is_some_and(|l| l.loader == umm_gamedef::UMM_KIND) {
        return umm_pack(files, full_name);
    }
    if let Some(l) = loader.filter(|l| l.loader == umm_gamedef::ROM_KIND) {
        return rom_pack(files, full_name, &l.root_folder);
    }
    if game.package_loader == umm_gamedef::ROM_KIND && loader.is_none() {
        return rom_mod(files, full_name);
    }
    if let Some(l) = loader.filter(|l| l.loader == umm_gamedef::GODOTML_KIND) {
        return godotml_pack(files, full_name, &l.root_folder);
    }
    if game.package_loader == umm_gamedef::GODOTML_KIND && loader.is_none() {
        // As r2modman's "package-zip" tracking: the whole package, as one zip.
        return Ok(BTreeMap::from([(
            format!("{}/{full_name}.ts.zip", umm_gamedef::GODOTML_MODS_DIR),
            Body::Zip,
        )]));
    }
    if let Some(l) = loader.filter(|l| l.loader == umm_gamedef::GDWEAVE_KIND) {
        return gdweave_pack(files, full_name, &l.root_folder);
    }
    if game.package_loader == umm_gamedef::GDWEAVE_KIND && loader.is_none() {
        return gdweave_mod(files, full_name);
    }
    if let Some(l) = loader {
        let root = format!("{}/", l.root_folder.trim_matches('/').to_lowercase());
        for (path, body) in files {
            let at_root = !path.contains('/');
            if root == "/" && at_root && PACKAGE_FILES.contains(&path.to_lowercase().as_str()) {
                continue;
            }
            // An empty root folder means the whole package.
            if root == "/" {
                out.insert(path, body);
            } else if path.to_lowercase().starts_with(&root) {
                out.insert(path[root.len()..].to_string(), body);
            }
        }
        if out.is_empty() {
            return Err(SourceError::Data {
                site: Site::Thunderstore,
                what: format!("{full_name} (mod loader)"),
                message: format!("no \"{}\" folder in the package", l.root_folder),
            });
        }
        return Ok(out);
    }

    let mut routes = Vec::new();
    flatten(rules, "", &mut routes);
    if routes.is_empty() {
        return Err(SourceError::Invalid(
            "this game's install rules are missing from Thunderstore's data".into(),
        ));
    }
    let default = routes
        .iter()
        .find(|r| r.default)
        .or(routes.first())
        .cloned()
        .expect("routes is not empty");

    let dest = |route: &Route, rel: &str| -> Result<String> {
        match route.tracking {
            TrackingMethod::Subdir | TrackingMethod::SubdirNoFlatten => {
                Ok(format!("{}/{full_name}/{rel}", route.path))
            }
            TrackingMethod::None | TrackingMethod::State => Ok(format!("{}/{rel}", route.path)),
            TrackingMethod::PackageZip | TrackingMethod::Unknown => {
                Err(SourceError::Invalid(format!(
                "{full_name}: this game installs packages to {} in a way UMM does not support yet",
                route.path
            )))
            }
        }
    };

    // Shimloader games: a folder holding a UE4SS mod (`Scripts/` or `dlls/` inside) keeps its
    // layout under the mod route, since UE4SS only starts `<mod>/Scripts/main.lua`. Flattened
    // like other files, its scripts would land beside `enabled.txt` and never run.
    let ue4ss_route = routes
        .iter()
        .find(|r| r.path.eq_ignore_ascii_case(umm_gamedef::SHIMLOADER_MOD_DIR));
    let ue4ss_roots: Vec<String> = match ue4ss_route {
        None => Vec::new(),
        Some(_) => {
            let mut roots: Vec<String> = files
                .keys()
                .filter_map(|p| {
                    let lower = p.to_lowercase();
                    let parts: Vec<&str> = lower.split('/').collect();
                    let i = parts[..parts.len() - 1]
                        .iter()
                        .position(|d| *d == "scripts" || *d == "dlls")?;
                    Some(parts[..i].iter().flat_map(|d| [*d, "/"]).collect())
                })
                .collect();
            roots.sort_by_key(|r| r.len());
            roots.dedup();
            roots
        }
    };

    for (path, body) in files {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() == 1 && PACKAGE_FILES.contains(&parts[0].to_lowercase().as_str()) {
            continue;
        }
        if let Some(route) = ue4ss_route {
            let lower = path.to_lowercase();
            // A folder named like a route (`mod/`, `pak/`) still decides first.
            let route_named = parts[..parts.len() - 1]
                .iter()
                .any(|d| routes.iter().any(|r| r.last == d.to_lowercase()));
            if let Some(root) = ue4ss_roots.iter().find(|r| lower.starts_with(r.as_str())) {
                if !route_named {
                    out.insert(dest(route, &path[root.len()..])?, body);
                    continue;
                }
            }
        }
        // The first folder on the way down that names a route takes the rest of the path. When
        // several routes end in that name (Resonite's `BepInEx/plugins` and
        // `Renderer/BepInEx/plugins`), the one whose whole path leads there wins.
        let routed = parts[..parts.len() - 1]
            .iter()
            .enumerate()
            .find_map(|(i, dir)| {
                let d = dir.to_lowercase();
                let lead = parts[..=i].join("/").to_lowercase();
                routes
                    .iter()
                    .find(|r| r.last == d && r.path.to_lowercase() == lead)
                    .or_else(|| routes.iter().find(|r| r.last == d))
                    .map(|r| (r, parts[i + 1..].join("/")))
            });
        let target = match routed {
            Some((route, rel)) => dest(route, &rel)?,
            None => {
                let file = parts[parts.len() - 1];
                let lower = file.to_lowercase();
                let route = routes
                    .iter()
                    .flat_map(|r| r.extensions.iter().map(move |e| (r, e)))
                    .filter(|(_, e)| lower.ends_with(e.as_str()))
                    .max_by_key(|(_, e)| e.len())
                    .map(|(r, _)| r)
                    .unwrap_or(&default);
                let rel = if route.tracking == TrackingMethod::SubdirNoFlatten {
                    path.clone()
                } else {
                    file.to_string()
                };
                dest(route, &rel)?
            }
        };
        out.insert(target, body);
    }
    if out.is_empty() {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: full_name.into(),
            message: "the package has no files to install".into(),
        });
    }
    Ok(out)
}

/// Lays out the MelonLoader package as r2modman does: everything but the package's own
/// files, at the game folder's root (`version.dll` there, `MelonLoader/` beside it). For
/// games whose mods each get a folder (`recursive`), only `MelonLoader/` and the proxy, and
/// only from MelonLoader 0.7, the first to load mods from subfolders.
fn melonloader_pack(files: Files, full_name: &str, recursive: bool) -> Result<Files> {
    let bad = |m: String| SourceError::Data {
        site: Site::Thunderstore,
        what: format!("{full_name} (mod loader)"),
        message: m,
    };
    if recursive {
        let version = files
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("manifest.json"))
            .and_then(|(_, b)| {
                let text = String::from_utf8_lossy(b.bytes()?);
                serde_json::from_str::<Manifest>(text.trim_start_matches('\u{feff}')).ok()
            })
            .map(|m| m.version_number)
            .unwrap_or_default();
        let min = umm_gamedef::min_loader_version(umm_gamedef::RECURSIVE_MELONLOADER_KIND)
            .expect("recursive MelonLoader has a minimum");
        if crate::thunderstore::index::compare_versions(&version, min) == std::cmp::Ordering::Less {
            return Err(bad(format!(
                "this game needs MelonLoader 0.7.0 or later, which loads each mod from its own folder; this package is {}",
                if version.is_empty() { "of an unknown version" } else { &version }
            )));
        }
    }
    let mut out = BTreeMap::new();
    for (path, body) in files {
        let lower = path.to_lowercase();
        let at_root = !lower.contains('/');
        let keep = if recursive {
            lower.starts_with("melonloader/") || lower == "version.dll" || lower == "winhttp.dll"
        } else {
            !(at_root && PACKAGE_FILES.contains(&lower.as_str()))
        };
        if keep {
            out.insert(path, body);
        }
    }
    if !out
        .keys()
        .any(|k| k.to_lowercase().starts_with("melonloader/"))
    {
        return Err(bad("no \"MelonLoader\" folder in the package".into()));
    }
    Ok(out)
}

/// Lays out a mod for a game whose MelonLoader loads each mod from its own folder, as
/// r2modman does: the package's `UserData/` goes to `UserData/<Owner-Name>/`, everything else
/// to `Mods/<Owner-Name>/`, keeping its paths. The package's own files go too: MelonLoader
/// only loads a mod folder that has a `manifest.json`.
fn recursive_melonloader_mod(files: Files, full_name: &str) -> Result<Files> {
    let mut out = BTreeMap::new();
    for (path, body) in files {
        let lower = path.to_lowercase();
        let target = match lower.strip_prefix("userdata/") {
            Some(_) => format!("UserData/{full_name}/{}", &path["userdata/".len()..]),
            None => format!("Mods/{full_name}/{path}"),
        };
        out.insert(target, body);
    }
    if out.is_empty() {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: full_name.into(),
            message: "the package has no files to install".into(),
        });
    }
    Ok(out)
}

/// Lays out the Lovely package as r2modman does: its proxy DLL at the zip's root goes to the
/// game folder's root, its `lovely/` folder to `mods/lovely/`. The rest is left out.
fn lovely_pack(files: Files, full_name: &str) -> Result<Files> {
    let mut out = BTreeMap::new();
    for (path, body) in files {
        let lower = path.to_lowercase();
        if umm_gamedef::LOVELY_PROXIES.contains(&lower.as_str()) {
            out.insert(path, body);
        } else if lower.starts_with("lovely/") {
            out.insert(format!("mods/{path}"), body);
        }
    }
    if !out.keys().any(|k| !k.contains('/')) {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: format!("{full_name} (mod loader)"),
            message: "no version.dll or winmm.dll at the package's root".into(),
        });
    }
    Ok(out)
}

/// Lays out a mod for a Lovely game as r2modman does: the whole package, its own files
/// included, in `mods/<Owner-Name>/` (Lovely needs each mod in its own folder).
fn lovely_mod(files: Files, full_name: &str) -> Result<Files> {
    let out: Files = files
        .into_iter()
        .map(|(path, body)| (format!("mods/{full_name}/{path}"), body))
        .collect();
    if out.is_empty() {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: full_name.into(),
            message: "the package has no files to install".into(),
        });
    }
    Ok(out)
}

/// Lays out the Rivet package as r2modman does: its proxy, `Rivet.ini` and `Rivet/` folder,
/// from the package's `RivetPack/` (which r2modman reads, whatever Thunderstore's data names
/// as its root folder), go to the game folder's root. The rest is left out.
fn rivet_pack(files: Files, full_name: &str, root_folder: &str) -> Result<Files> {
    let in_pack = files
        .keys()
        .any(|k| k.to_ascii_lowercase().starts_with("rivetpack/"));
    let root = match (in_pack, root_folder.trim_matches('/')) {
        (true, _) => "rivetpack/".to_string(),
        (false, "") => String::new(),
        (false, r) => format!("{}/", r.to_ascii_lowercase()),
    };
    let mut out = BTreeMap::new();
    for (path, body) in files {
        let lower = path.to_ascii_lowercase();
        let Some(rel) = lower.strip_prefix(&root) else {
            continue;
        };
        if rel == "version.dll" || rel == "rivet.ini" || rel.starts_with("rivet/") {
            out.insert(path[path.len() - rel.len()..].to_string(), body);
        }
    }
    if !out.contains_key(umm_gamedef::RIVET_PROXY)
        || !out
            .keys()
            .any(|k| k.eq_ignore_ascii_case(umm_gamedef::RIVET_LOADER))
    {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: format!("{full_name} (mod loader)"),
            message: "no version.dll and Rivet/Loader.dll in the package".into(),
        });
    }
    Ok(out)
}

/// Lays out the MIO Mod Loader package as r2modman does: its proxy and `mio-mod-loader/`
/// (under the package's root folder) go to the game folder's root. The rest is left out.
fn mio_pack(files: Files, full_name: &str, root_folder: &str) -> Result<Files> {
    let root = match root_folder.trim_matches('/') {
        "" => String::new(),
        r => format!("{}/", r.to_ascii_lowercase()),
    };
    let mut out = BTreeMap::new();
    for (path, body) in files {
        let lower = path.to_ascii_lowercase();
        let Some(rel) = lower.strip_prefix(&root) else {
            continue;
        };
        if rel == "winhttp.dll" || rel.starts_with("mio-mod-loader/") {
            out.insert(path[path.len() - rel.len()..].to_string(), body);
        }
    }
    if !out.contains_key(umm_gamedef::MIO_PROXY)
        || !out
            .keys()
            .any(|k| k.eq_ignore_ascii_case(umm_gamedef::MIO_LOADER))
    {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: format!("{full_name} (mod loader)"),
            message: "no winhttp.dll and mio-mod-loader/ in the package".into(),
        });
    }
    Ok(out)
}

/// Lays out a mod for the MIO Mod Loader as r2modman does: the folder holding its
/// `mod.json` (the shallowest; the package's root included) goes to `mods/<Owner-Name>/`.
fn mio_mod(files: Files, full_name: &str) -> Result<Files> {
    let folder = files
        .keys()
        .filter_map(|k| {
            let (dir, name) = k.rsplit_once('/').unwrap_or(("", k));
            name.eq_ignore_ascii_case("mod.json").then_some(dir)
        })
        .min_by_key(|d| {
            (
                if d.is_empty() {
                    0
                } else {
                    d.matches('/').count() + 1
                },
                d.to_string(),
            )
        })
        .map(str::to_string)
        .ok_or_else(|| SourceError::Data {
            site: Site::Thunderstore,
            what: full_name.into(),
            message: "no mod.json in the package".into(),
        })?;
    let prefix = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    Ok(files
        .into_iter()
        .filter_map(|(path, body)| {
            let rel = path.strip_prefix(&prefix)?;
            Some((
                format!("{}/{full_name}/{rel}", umm_gamedef::MIO_MODS_DIR),
                body,
            ))
        })
        .collect())
}

/// Lays out the Unity Mod Manager package as r2modman does: `UMM/Core/` and Unity Doorstop's
/// files (its proxy, config, version and `doorstop_libs/`) keep their place. The rest
/// (`run_umm.sh`, for Linux, among it) is left out.
fn umm_pack(files: Files, full_name: &str) -> Result<Files> {
    let out: Files = files
        .into_iter()
        .filter(|(path, _)| {
            let lower = path.to_ascii_lowercase();
            lower.starts_with("umm/core/")
                || lower.starts_with("doorstop_libs/")
                || umm_gamedef::DOORSTOP_FILES.contains(&lower.as_str())
        })
        .collect();
    let target = umm_gamedef::DoorstopTarget::UnityModManager.target();
    if !out.keys().any(|k| k.eq_ignore_ascii_case(target)) {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: format!("{full_name} (mod loader)"),
            message: format!("no {target} in the package"),
        });
    }
    Ok(out)
}

/// Lays out the Return of Modding package (or Hell2Modding) as r2modman does: what its root
/// folder holds, its proxy DLL, goes to the game folder's root; UMM moves the proxy next to
/// the game's exe when deploying. The package's own files are left out.
fn rom_pack(files: Files, full_name: &str, root_folder: &str) -> Result<Files> {
    let root = match root_folder.trim_matches('/') {
        "" => String::new(),
        r => format!("{}/", r.to_ascii_lowercase()),
    };
    let mut out = BTreeMap::new();
    for (path, body) in files {
        let lower = path.to_ascii_lowercase();
        let Some(rel) = lower.strip_prefix(&root) else {
            continue;
        };
        if rel.contains('/') || PACKAGE_FILES.contains(&rel) {
            continue;
        }
        out.insert(path[path.len() - rel.len()..].to_string(), body);
    }
    if !out
        .keys()
        .any(|k| umm_gamedef::ROM_PROXIES.contains(&k.to_ascii_lowercase().as_str()))
    {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: format!("{full_name} (mod loader)"),
            message: format!(
                "no {} in the package",
                umm_gamedef::ROM_PROXIES.join(" or ")
            ),
        });
    }
    Ok(out)
}

/// Lays out a Return of Modding mod as r2modman does: its `plugins/`, `plugins_data/` and
/// `config/` folders each go to the loader's folder of that name, in `<Owner-Name>/` (the
/// mod's GUID to the loader); everything else, its `manifest.json` included (the loader reads
/// it), goes to `plugins/<Owner-Name>/`.
fn rom_mod(files: Files, full_name: &str) -> Result<Files> {
    let dir = umm_gamedef::ROM_DIR;
    let out: Files = files
        .into_iter()
        .map(|(path, body)| {
            let inner = path
                .get(dir.len() + 1..)
                .filter(|_| {
                    path.to_ascii_lowercase()
                        .starts_with(&format!("{}/", dir.to_ascii_lowercase()))
                })
                .unwrap_or(&path)
                .to_string();
            let (first, rest) = inner.split_once('/').unwrap_or(("", &inner));
            let route = ["plugins", "plugins_data", "config"]
                .into_iter()
                .find(|r| first.eq_ignore_ascii_case(r));
            let target = match route {
                Some(r) => format!("{dir}/{r}/{full_name}/{rest}"),
                None => format!("{dir}/plugins/{full_name}/{inner}"),
            };
            (target, body)
        })
        .collect();
    if out.is_empty() {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: full_name.into(),
            message: "the package has no files to install".into(),
        });
    }
    Ok(out)
}

/// Lays out the Godot Mod Loader package as r2modman does: its `addons/mod_loader/` and
/// `addons/JSON_Schema_Validator/` folders (under the package's root folder). The rest is
/// left out.
fn godotml_pack(files: Files, full_name: &str, root_folder: &str) -> Result<Files> {
    let root = match root_folder.trim_matches('/') {
        "" => String::new(),
        r => format!("{}/", r.to_ascii_lowercase()),
    };
    let mut out = BTreeMap::new();
    for (path, body) in files {
        let lower = path.to_ascii_lowercase();
        let Some(rel) = lower.strip_prefix(&root) else {
            continue;
        };
        if rel.starts_with("addons/mod_loader/") || rel.starts_with("addons/json_schema_validator/")
        {
            out.insert(path[path.len() - rel.len()..].to_string(), body);
        }
    }
    if !out.keys().any(|k| k.starts_with("addons/mod_loader/")) {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: format!("{full_name} (mod loader)"),
            message: "no addons/mod_loader/ in the package".into(),
        });
    }
    Ok(out)
}

/// Lays out the GDWeave package as r2modman does: its proxy DLL and its `GDWeave/` folder
/// (under the package's root folder) keep their place. The rest is left out.
fn gdweave_pack(files: Files, full_name: &str, root_folder: &str) -> Result<Files> {
    let root = match root_folder.trim_matches('/') {
        "" => String::new(),
        r => format!("{}/", r.to_ascii_lowercase()),
    };
    let proxy = umm_gamedef::GDWEAVE_PROXY;
    let dir = format!("{}/", umm_gamedef::GDWEAVE_DIR.to_lowercase());
    let mut out = BTreeMap::new();
    for (path, body) in files {
        let Some(rel) = path
            .to_ascii_lowercase()
            .strip_prefix(&root)
            .map(|r| path[path.len() - r.len()..].to_string())
        else {
            continue;
        };
        let lower = rel.to_ascii_lowercase();
        if lower == proxy {
            out.insert(proxy.to_string(), body);
        } else if let Some(inside) = lower.strip_prefix(&dir) {
            let inside = &rel[rel.len() - inside.len()..];
            out.insert(format!("{}/{inside}", umm_gamedef::GDWEAVE_DIR), body);
        }
    }
    let core = format!("{}/core/", umm_gamedef::GDWEAVE_DIR);
    if !out.contains_key(proxy) || !out.keys().any(|k| k.starts_with(&core)) {
        return Err(SourceError::Data {
            site: Site::Thunderstore,
            what: format!("{full_name} (mod loader)"),
            message: "no winmm.dll and GDWeave/core/ in the package".into(),
        });
    }
    Ok(out)
}

/// Lays out a mod for a GDWeave game as r2modman does: the folder holding the mod's own
/// `manifest.json` (not Thunderstore's, at the zip's root), the shallowest one, goes to
/// `GDWeave/mods/`, keeping its name (GDWeave expects it to match the mod's id).
fn gdweave_mod(files: Files, full_name: &str) -> Result<Files> {
    let folder = files
        .keys()
        .filter_map(|k| {
            let (dir, name) = k.rsplit_once('/')?;
            name.eq_ignore_ascii_case("manifest.json").then_some(dir)
        })
        .min_by_key(|d| (d.matches('/').count(), d.to_string()))
        .map(str::to_string)
        .ok_or_else(|| SourceError::Data {
            site: Site::Thunderstore,
            what: full_name.into(),
            message: "no GDWeave mod folder (a folder with its own manifest.json) in the package"
                .into(),
        })?;
    let name = folder.rsplit('/').next().unwrap_or(&folder).to_string();
    let prefix = format!("{folder}/");
    Ok(files
        .into_iter()
        .filter_map(|(path, body)| {
            let rel = path.strip_prefix(&prefix)?;
            Some((
                format!("{}/mods/{name}/{rel}", umm_gamedef::GDWEAVE_DIR),
                body,
            ))
        })
        .collect())
}

/// Lays out Shimloader's pack as r2modman does: the proxy DLL at the zip's root, UE4SS and
/// its settings go next to the game's real exe (`<project>/Binaries/Win64`); UE4SS's own
/// mods go to Shimloader's mod folder. Everything else in the zip is left out.
fn shimloader_pack(files: Files, full_name: &str, project: &str) -> Result<Files> {
    let bad = |m: &str| SourceError::Data {
        site: Site::Thunderstore,
        what: format!("{full_name} (mod loader)"),
        message: m.to_string(),
    };
    if project.trim_matches('/').is_empty() {
        return Err(bad(
            "Thunderstore does not say which folder holds this game's exe",
        ));
    }
    let bin = umm_gamedef::unreal_binaries_dir(project);
    let mut out = BTreeMap::new();
    let (mut proxy, mut ue4ss) = (false, false);
    for (path, body) in files {
        let lower = path.to_lowercase();
        let target = if !lower.contains('/') && lower.ends_with(".dll") {
            proxy = true;
            format!("{bin}/{path}")
        } else if lower == "ue4ss/ue4ss.dll" {
            ue4ss = true;
            format!("{bin}/ue4ss.dll")
        } else if lower == "ue4ss/ue4ss-settings.ini" {
            format!("{bin}/UE4SS-settings.ini")
        } else if lower.starts_with("ue4ss/mods/") {
            format!("shimloader/mod/{}", &path["ue4ss/mods/".len()..])
        } else {
            continue;
        };
        out.insert(target, body);
    }
    if !proxy || !ue4ss {
        return Err(bad("expected a proxy DLL at the root and UE4SS/ue4ss.dll"));
    }
    Ok(out)
}

/// Writes planned files under `dir`, unpacking each from the zip they were planned from.
pub fn write<R: Read + Seek>(files: &Files, zip: ZipArchive<R>, dir: &Path) -> Result<()> {
    let mut zip = zip;
    let mut whole = Vec::new();
    for (rel, body) in files {
        let rel = RelPath::parse(rel).map_err(|e| SourceError::Invalid(format!("{rel}: {e}")))?;
        let p = rel.to_path(dir);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(io_err(format!("creating {}", parent.display())))?;
        }
        let mut out = fs::File::create(&p).map_err(io_err(format!("creating {}", p.display())))?;
        match body {
            Body::Bytes(b) => std::io::Write::write_all(&mut out, b)
                .map_err(io_err(format!("writing {}", p.display())))?,
            Body::Entry(i) => {
                let mut f = zip.by_index(*i).map_err(|e| bad_zip(e.to_string()))?;
                std::io::copy(&mut f, &mut out)
                    .map_err(io_err(format!("writing {}", p.display())))?;
            }
            // Written last: the zip is let go to copy it.
            Body::Zip => whole.push(p),
        }
    }
    if !whole.is_empty() {
        let mut inner = zip.into_inner();
        for p in whole {
            inner
                .seek(std::io::SeekFrom::Start(0))
                .map_err(io_err(format!("reading the package for {}", p.display())))?;
            let mut out =
                fs::File::create(&p).map_err(io_err(format!("creating {}", p.display())))?;
            std::io::copy(&mut inner, &mut out)
                .map_err(io_err(format!("writing {}", p.display())))?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::thunderstore::ecosystem::{tests::SAMPLE, Ecosystem};
    use std::io::Write;

    /// [`plan`] for a zip in memory, each file's bytes read: what [`write`] would write.
    pub fn plan_bytes(
        zip: &[u8],
        full_name: &str,
        game: &R2modmanGame,
        loader: Option<&ModloaderPackage>,
    ) -> Result<BTreeMap<String, Vec<u8>>> {
        let mut archive = open(Cursor::new(zip))?;
        let files = plan(&mut archive, full_name, game, loader)?;
        Ok(files
            .into_iter()
            .map(|(k, b)| {
                let bytes = match b {
                    Body::Bytes(b) => b,
                    Body::Zip => zip.to_vec(),
                    Body::Entry(i) => {
                        let mut f = archive.by_index(i).unwrap();
                        let mut buf = Vec::new();
                        f.read_to_end(&mut buf).unwrap();
                        buf
                    }
                };
                (k, bytes)
            })
            .collect())
    }

    /// Planned files are unpacked from the zip as they are written: entries, bytes read
    /// already, and the whole zip for a game that loads packages as zips.
    #[test]
    fn writes_planned_files_from_the_zip() {
        let bytes = zip_of(&[("manifest.json", "{}"), ("plugins/a.dll", "aaa")]);
        let mut zip = open(Cursor::new(bytes.clone())).unwrap();
        let mut files = entries(&mut zip).unwrap();
        assert_eq!(files["manifest.json"], Body::Bytes(b"{}".to_vec()));
        assert!(matches!(files["plugins/a.dll"], Body::Entry(_)));
        files.insert("mods/Ann-A.ts.zip".into(), Body::Zip);
        let tmp = tempfile::tempdir().unwrap();
        write(&files, zip, tmp.path()).unwrap();
        assert_eq!(fs::read(tmp.path().join("plugins/a.dll")).unwrap(), b"aaa");
        assert_eq!(fs::read(tmp.path().join("manifest.json")).unwrap(), b"{}");
        assert_eq!(
            fs::read(tmp.path().join("mods/Ann-A.ts.zip")).unwrap(),
            bytes
        );
        assert_eq!(unpacked_size(&open(Cursor::new(bytes)).unwrap()), Some(5));
    }

    pub fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in files {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(body.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn rules() -> R2modmanGame {
        let eco = Ecosystem::parse(SAMPLE.as_bytes()).unwrap();
        eco.community("lethal-company").unwrap().r2.clone()
    }

    #[test]
    fn plugin_packages_follow_the_routes() {
        let zip = zip_of(&[
            (
                "manifest.json",
                r#"{"name":"MoreThings","version_number":"1.0.0","dependencies":["BepInEx-BepInExPack-5.4.2100"]}"#,
            ),
            ("README.md", "hi"),
            ("icon.png", "png"),
            ("MoreThings.dll", "a"),
            ("Patch.mm.dll", "m"),
            ("BepInEx/plugins/Sub/Extra.dll", "b"),
            ("config/more.cfg", "c"),
            ("patchers/P.dll", "p"),
            ("assets/sound.wav", "s"),
        ]);
        let m = manifest(&zip).unwrap().unwrap();
        assert_eq!(m.dependencies, ["BepInEx-BepInExPack-5.4.2100"]);
        let out = plan_bytes(&zip, "Ann-MoreThings", &rules(), None).unwrap();
        let keys: Vec<&str> = out.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "BepInEx/config/more.cfg",
                "BepInEx/monomod/Ann-MoreThings/Patch.mm.dll",
                "BepInEx/patchers/Ann-MoreThings/P.dll",
                "BepInEx/plugins/Ann-MoreThings/MoreThings.dll",
                "BepInEx/plugins/Ann-MoreThings/Sub/Extra.dll",
                "BepInEx/plugins/Ann-MoreThings/sound.wav",
            ]
        );
    }

    #[test]
    fn the_loader_pack_goes_to_the_game_folder() {
        let eco = Ecosystem::parse(SAMPLE.as_bytes()).unwrap();
        let zip = zip_of(&[
            ("manifest.json", "{}"),
            ("BepInExPack/winhttp.dll", "w"),
            ("BepInExPack/doorstop_config.ini", "[General]"),
            ("BepInExPack/BepInEx/core/BepInEx.Preloader.dll", "p"),
        ]);
        let out = plan_bytes(
            &zip,
            "BepInEx-BepInExPack",
            &rules(),
            eco.modloader("BepInEx-BepInExPack"),
        )
        .unwrap();
        let keys: Vec<&str> = out.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "BepInEx/core/BepInEx.Preloader.dll",
                "doorstop_config.ini",
                "winhttp.dll"
            ]
        );
    }

    #[test]
    fn the_shimloader_pack_goes_next_to_the_real_exe() {
        let zip = zip_of(&[
            ("manifest.json", "{}"),
            ("dwmapi.dll", "shim"),
            ("UE4SS/dwmapi.dll", "ue4ss's own proxy"),
            ("UE4SS/UE4SS.dll", "ue4ss"),
            ("UE4SS/UE4SS-settings.ini", "[General]"),
            ("UE4SS/LICENSE", "mit"),
            ("UE4SS/Mods/mods.txt", "Keybinds : 1"),
            ("UE4SS/Mods/Keybinds/Scripts/main.lua", "--"),
        ]);
        let mut game = rules();
        game.data_folder_name = "Pal".into();
        let pack = ModloaderPackage {
            package_id: "Thunderstore-unreal_shimloader".into(),
            root_folder: String::new(),
            loader: "shimloader".into(),
        };
        let out = plan_bytes(&zip, "Thunderstore-unreal_shimloader", &game, Some(&pack)).unwrap();
        let keys: Vec<&str> = out.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "Pal/Binaries/Win64/UE4SS-settings.ini",
                "Pal/Binaries/Win64/dwmapi.dll",
                "Pal/Binaries/Win64/ue4ss.dll",
                "shimloader/mod/Keybinds/Scripts/main.lua",
                "shimloader/mod/mods.txt",
            ]
        );
        assert_eq!(out["Pal/Binaries/Win64/dwmapi.dll"], b"shim");

        game.data_folder_name.clear();
        assert!(plan_bytes(&zip, "Thunderstore-unreal_shimloader", &game, Some(&pack)).is_err());
    }

    fn shimloader_game() -> R2modmanGame {
        let mut game = rules();
        let route = |r: &str, t: &str| -> InstallRule {
            serde_json::from_str(&format!(r#"{{"route":"{r}","trackingMethod":"{t}"}}"#)).unwrap()
        };
        game.install_rules = vec![
            InstallRule {
                is_default_location: true,
                ..route("shimloader/mod", "subdir")
            },
            route("shimloader/pak", "subdir"),
            route("shimloader/cfg", "none"),
        ];
        game
    }

    #[test]
    fn ue4ss_mod_folders_keep_their_layout() {
        // As RVChat ships: the mod's folder, its Scripts/ beneath.
        let zip = zip_of(&[
            ("manifest.json", "{}"),
            ("README.md", "hi"),
            ("RVChat/config.ini", "c"),
            ("RVChat/enabled.txt", "1"),
            ("RVChat/Scripts/main.lua", "m"),
            ("RVChat/Scripts/rvchat_core.lua", "r"),
        ]);
        let out = plan_bytes(&zip, "siko-RVChat", &shimloader_game(), None).unwrap();
        let keys: Vec<&str> = out.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "shimloader/mod/siko-RVChat/Scripts/main.lua",
                "shimloader/mod/siko-RVChat/Scripts/rvchat_core.lua",
                "shimloader/mod/siko-RVChat/config.ini",
                "shimloader/mod/siko-RVChat/enabled.txt",
            ]
        );

        // Scripts/ at the zip's root, and folders named like routes, as before.
        let zip = zip_of(&[
            ("Scripts/main.lua", "m"),
            ("enabled.txt", "1"),
            ("mod/dlls/main.dll", "d"),
            ("pak/Blue.pak", "p"),
            ("cfg/a.cfg", "c"),
        ]);
        let out = plan_bytes(&zip, "Ann-Two", &shimloader_game(), None).unwrap();
        let keys: Vec<&str> = out.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "shimloader/cfg/a.cfg",
                "shimloader/mod/Ann-Two/Scripts/main.lua",
                "shimloader/mod/Ann-Two/dlls/main.dll",
                "shimloader/mod/Ann-Two/enabled.txt",
                "shimloader/pak/Ann-Two/Blue.pak",
            ]
        );
    }

    #[test]
    fn melonloader_packages_and_mods() {
        let pack = |version: &str| {
            zip_of(&[
                (
                    "manifest.json",
                    &format!(r#"{{"name":"MelonLoader","version_number":"{version}"}}"#),
                ),
                ("README.md", "r"),
                ("version.dll", "p"),
                ("NOTICE.txt", "n"),
                ("MelonLoader/net6/MelonLoader.dll", "m"),
            ])
        };
        let entry = |loader: &str| ModloaderPackage {
            package_id: "LavaGang-MelonLoader".into(),
            root_folder: String::new(),
            loader: loader.into(),
        };
        let keys = |m: &BTreeMap<String, Vec<u8>>| m.keys().cloned().collect::<Vec<_>>();

        // As BONELAB: everything but the package's files, and mods by the schema's routes.
        let mut bonelab = rules();
        bonelab.package_loader = "melonloader".into();
        bonelab.install_rules = serde_json::from_str(
            r#"[{"route": "Mods", "defaultFileExtensions": [".dll"], "trackingMethod": "state", "isDefaultLocation": true},
                {"route": "UserLibs", "defaultFileExtensions": [".lib.dll"], "trackingMethod": "state"},
                {"route": "UserData", "trackingMethod": "state"}]"#,
        )
        .unwrap();
        let out = plan_bytes(
            &pack("0.6.1"),
            "LavaGang-MelonLoader",
            &bonelab,
            Some(&entry("melonloader")),
        )
        .unwrap();
        assert_eq!(
            keys(&out),
            [
                "MelonLoader/net6/MelonLoader.dll",
                "NOTICE.txt",
                "version.dll"
            ]
        );
        let zip = zip_of(&[("A.dll", "a"), ("Z.lib.dll", "z"), ("UserData/a.cfg", "c")]);
        let out = plan_bytes(&zip, "Ann-A", &bonelab, None).unwrap();
        assert_eq!(
            keys(&out),
            ["Mods/A.dll", "UserData/a.cfg", "UserLibs/Z.lib.dll"]
        );

        // As Schedule I: only MelonLoader/ and the proxy, from MelonLoader 0.7 on.
        let mut schedule = rules();
        schedule.package_loader = "recursive-melonloader".into();
        schedule.install_rules.clear();
        let recursive = entry("recursive-melonloader");
        let out = plan_bytes(
            &pack("0.7.3"),
            "LavaGang-MelonLoader",
            &schedule,
            Some(&recursive),
        )
        .unwrap();
        assert_eq!(
            keys(&out),
            ["MelonLoader/net6/MelonLoader.dll", "version.dll"]
        );
        let err = plan_bytes(
            &pack("0.6.6"),
            "LavaGang-MelonLoader",
            &schedule,
            Some(&recursive),
        )
        .unwrap_err();
        assert!(err.to_string().contains("0.7.0 or later"), "{err}");
    }

    #[test]
    fn lovely_packages_and_mods() {
        let mut balatro = rules();
        balatro.package_loader = "lovely".into();
        balatro.install_rules.clear();
        let entry = ModloaderPackage {
            package_id: "Thunderstore-lovely".into(),
            root_folder: String::new(),
            loader: "lovely".into(),
        };
        let keys = |m: &BTreeMap<String, Vec<u8>>| m.keys().cloned().collect::<Vec<_>>();
        let pack = zip_of(&[
            ("manifest.json", "{}"),
            ("README.md", "r"),
            ("winmm.dll", "p"),
            ("lovely/config.toml", "c"),
        ]);
        let out = plan_bytes(&pack, "Thunderstore-lovely", &balatro, Some(&entry)).unwrap();
        assert_eq!(keys(&out), ["mods/lovely/config.toml", "winmm.dll"]);
        let empty = zip_of(&[("manifest.json", "{}"), ("lovely/config.toml", "c")]);
        assert!(plan_bytes(&empty, "Thunderstore-lovely", &balatro, Some(&entry)).is_err());

        let zip = zip_of(&[
            ("manifest.json", "{}"),
            ("lovely.toml", "l"),
            ("src/core.lua", "s"),
        ]);
        let out = plan_bytes(&zip, "Steamodded-smods", &balatro, None).unwrap();
        assert_eq!(
            keys(&out),
            [
                "mods/Steamodded-smods/lovely.toml",
                "mods/Steamodded-smods/manifest.json",
                "mods/Steamodded-smods/src/core.lua",
            ]
        );
    }

    #[test]
    fn rivet_packages_and_mods() {
        let mut sm = rules();
        sm.package_loader = "rivet".into();
        sm.install_rules.clear();
        let entry = ModloaderPackage {
            package_id: "ReDoIngMods-Rivet".into(),
            root_folder: "Rivet".into(),
            loader: "rivet".into(),
        };
        let keys = |m: &BTreeMap<String, Vec<u8>>| m.keys().cloned().collect::<Vec<_>>();
        let pack = zip_of(&[
            ("manifest.json", "{}"),
            ("RivetPack/version.dll", "p"),
            ("RivetPack/Rivet.ini", "[Doorstop]"),
            ("RivetPack/Rivet/Loader.dll", "l"),
            ("RivetPack/Rivet/Mods/.keep", ""),
        ]);
        let out = plan_bytes(&pack, "ReDoIngMods-Rivet", &sm, Some(&entry)).unwrap();
        assert_eq!(
            keys(&out),
            [
                "Rivet.ini",
                "Rivet/Loader.dll",
                "Rivet/Mods/.keep",
                "version.dll"
            ]
        );
        let empty = zip_of(&[("RivetPack/version.dll", "p")]);
        assert!(plan_bytes(&empty, "ReDoIngMods-Rivet", &sm, Some(&entry)).is_err());

        // A mod: the whole package, in its own folder.
        let zip = zip_of(&[("manifest.json", "{}"), ("Mine.dll", "d")]);
        assert_eq!(
            keys(&plan_bytes(&zip, "Me-Mine", &sm, None).unwrap()),
            [
                "Rivet/Mods/Me-Mine/Mine.dll",
                "Rivet/Mods/Me-Mine/manifest.json"
            ]
        );
    }

    #[test]
    fn mio_packages_and_mods() {
        let mut mio = rules();
        mio.package_loader = "mio".into();
        mio.install_rules.clear();
        let entry = ModloaderPackage {
            package_id: "MIO_Modding-MioModLoader".into(),
            root_folder: "MioModLoader".into(),
            loader: "mio".into(),
        };
        let keys = |m: &BTreeMap<String, Vec<u8>>| m.keys().cloned().collect::<Vec<_>>();
        let pack = zip_of(&[
            ("manifest.json", "{}"),
            ("MioModLoader/winhttp.dll", "p"),
            ("MioModLoader/mio-mod-loader/MioModLoader.dll", "l"),
            (
                "MioModLoader/mio-mod-loader/dotnet/host/fxr/hostfxr.dll",
                "d",
            ),
            ("MioModLoader/INSTALL.txt", "i"),
        ]);
        let out = plan_bytes(&pack, "MIO_Modding-MioModLoader", &mio, Some(&entry)).unwrap();
        assert_eq!(
            keys(&out),
            [
                "mio-mod-loader/MioModLoader.dll",
                "mio-mod-loader/dotnet/host/fxr/hostfxr.dll",
                "winhttp.dll"
            ]
        );
        let empty = zip_of(&[("MioModLoader/winhttp.dll", "p")]);
        assert!(plan_bytes(&empty, "MIO_Modding-MioModLoader", &mio, Some(&entry)).is_err());

        // The folder with the mod's mod.json, wherever it is; Thunderstore's own files only
        // when they are in it.
        for (prefix, expected) in [
            (
                "",
                vec![
                    "mods/Me-Mine/Mine.dll",
                    "mods/Me-Mine/icon.png",
                    "mods/Me-Mine/manifest.json",
                    "mods/Me-Mine/mod.json",
                ],
            ),
            (
                "Mine/",
                vec!["mods/Me-Mine/Mine.dll", "mods/Me-Mine/mod.json"],
            ),
        ] {
            let zip = zip_of(&[
                ("manifest.json", "{}"),
                ("icon.png", "i"),
                (&format!("{prefix}mod.json"), "{}"),
                (&format!("{prefix}Mine.dll"), "d"),
            ]);
            assert_eq!(
                keys(&plan_bytes(&zip, "Me-Mine", &mio, None).unwrap()),
                expected,
                "{prefix}"
            );
        }
        let none = zip_of(&[("manifest.json", "{}"), ("Mine.dll", "d")]);
        assert!(plan_bytes(&none, "Me-Mine", &mio, None).is_err());
    }

    #[test]
    fn unity_mod_manager_package() {
        let mut adofai = rules();
        adofai.package_loader = "umm".into();
        let entry = ModloaderPackage {
            package_id: "UMM-UMM".into(),
            root_folder: "UMM".into(),
            loader: "umm".into(),
        };
        let keys = |m: &BTreeMap<String, Vec<u8>>| m.keys().cloned().collect::<Vec<_>>();
        let pack = zip_of(&[
            ("manifest.json", "{}"),
            ("UMM/Core/UnityModManager.dll", "u"),
            ("UMM/Core/0Harmony.dll", "h"),
            ("winhttp.dll", "p"),
            ("doorstop_config.ini", "c"),
            (".doorstop_version", "4"),
            ("run_umm.sh", "s"),
        ]);
        let out = plan_bytes(&pack, "UMM-UMM", &adofai, Some(&entry)).unwrap();
        assert_eq!(
            keys(&out),
            [
                ".doorstop_version",
                "UMM/Core/0Harmony.dll",
                "UMM/Core/UnityModManager.dll",
                "doorstop_config.ini",
                "winhttp.dll"
            ]
        );
        let empty = zip_of(&[("winhttp.dll", "p")]);
        assert!(plan_bytes(&empty, "UMM-UMM", &adofai, Some(&entry)).is_err());
    }

    #[test]
    fn return_of_modding_packages_and_mods() {
        let mut rorr = rules();
        rorr.package_loader = "return-of-modding".into();
        rorr.install_rules.clear();
        let entry = ModloaderPackage {
            package_id: "ReturnOfModding-ReturnOfModding".into(),
            root_folder: "ReturnOfModdingPack".into(),
            loader: "return-of-modding".into(),
        };
        let keys = |m: &BTreeMap<String, Vec<u8>>| m.keys().cloned().collect::<Vec<_>>();
        let pack = zip_of(&[
            ("manifest.json", "{}"),
            ("CHANGELOG.md", "c"),
            ("ReturnOfModdingPack/version.dll", "p"),
        ]);
        let out = plan_bytes(
            &pack,
            "ReturnOfModding-ReturnOfModding",
            &rorr,
            Some(&entry),
        )
        .unwrap();
        assert_eq!(keys(&out), ["version.dll"]);
        let hell2 = zip_of(&[("ReturnOfModdingPack/d3d12.dll", "p")]);
        let out = plan_bytes(&hell2, "Hell2Modding-Hell2Modding", &rorr, Some(&entry)).unwrap();
        assert_eq!(keys(&out), ["d3d12.dll"]);
        let empty = zip_of(&[("manifest.json", "{}")]);
        assert!(plan_bytes(
            &empty,
            "ReturnOfModding-ReturnOfModding",
            &rorr,
            Some(&entry)
        )
        .is_err());

        // A mod: its own files (the manifest included) to plugins/, its folders to theirs.
        let zip = zip_of(&[
            ("manifest.json", "{}"),
            ("icon.png", "i"),
            ("main.lua", "m"),
            ("lib/util.lua", "u"),
            ("plugins_data/sprites/a.png", "a"),
            ("config/defaults.cfg", "c"),
        ]);
        let out = plan_bytes(&zip, "Me-Mine", &rorr, None).unwrap();
        assert_eq!(
            keys(&out),
            [
                "ReturnOfModding/config/Me-Mine/defaults.cfg",
                "ReturnOfModding/plugins/Me-Mine/icon.png",
                "ReturnOfModding/plugins/Me-Mine/lib/util.lua",
                "ReturnOfModding/plugins/Me-Mine/main.lua",
                "ReturnOfModding/plugins/Me-Mine/manifest.json",
                "ReturnOfModding/plugins_data/Me-Mine/sprites/a.png",
            ]
        );
        // Already laid out from the loader's folder.
        let zip = zip_of(&[("ReturnOfModding/plugins/main.lua", "m")]);
        let out = plan_bytes(&zip, "Me-Mine", &rorr, None).unwrap();
        assert_eq!(keys(&out), ["ReturnOfModding/plugins/Me-Mine/main.lua"]);
    }

    #[test]
    fn godotml_packages_and_mods() {
        let mut brotato = rules();
        brotato.package_loader = "godotml".into();
        let entry = ModloaderPackage {
            package_id: "GodotModding-GodotModLoader".into(),
            root_folder: String::new(),
            loader: "godotml".into(),
        };
        let keys = |m: &BTreeMap<String, Vec<u8>>| m.keys().cloned().collect::<Vec<_>>();
        let pack = zip_of(&[
            ("manifest.json", "{}"),
            ("addons/mod_loader/mod_loader.gd", "l"),
            ("addons/JSON_Schema_Validator/v.gd", "v"),
            ("README.md", "r"),
        ]);
        let out = plan_bytes(&pack, "GodotModding-GodotModLoader", &brotato, Some(&entry)).unwrap();
        assert_eq!(
            keys(&out),
            [
                "addons/JSON_Schema_Validator/v.gd",
                "addons/mod_loader/mod_loader.gd"
            ]
        );
        let empty = zip_of(&[("manifest.json", "{}")]);
        assert!(plan_bytes(
            &empty,
            "GodotModding-GodotModLoader",
            &brotato,
            Some(&entry)
        )
        .is_err());

        // A mod: the package zip itself, whatever the install rules.
        let zip = zip_of(&[
            ("manifest.json", "{}"),
            ("mods-unpacked/Me-Mine/mod_main.gd", "m"),
        ]);
        for rules in [brotato.install_rules.clone(), Vec::new()] {
            let game = R2modmanGame {
                install_rules: rules,
                ..brotato.clone()
            };
            let out = plan_bytes(&zip, "Me-Mine", &game, None).unwrap();
            assert_eq!(keys(&out), ["mods/Me-Mine.ts.zip"]);
            assert_eq!(out["mods/Me-Mine.ts.zip"], zip);
        }
    }

    #[test]
    fn gdweave_packages_and_mods() {
        let mut webfishing = rules();
        webfishing.package_loader = "gdweave".into();
        webfishing.install_rules.clear();
        let entry = ModloaderPackage {
            package_id: "NotNet-GDWeave".into(),
            root_folder: String::new(),
            loader: "gdweave".into(),
        };
        let keys = |m: &BTreeMap<String, Vec<u8>>| m.keys().cloned().collect::<Vec<_>>();
        let pack = zip_of(&[
            ("manifest.json", "{}"),
            ("README.md", "r"),
            ("winmm.dll", "p"),
            ("GDWeave/core/GDWeave.dll", "c"),
            ("GDWeave/mods/.keep", ""),
        ]);
        let out = plan_bytes(&pack, "NotNet-GDWeave", &webfishing, Some(&entry)).unwrap();
        assert_eq!(
            keys(&out),
            [
                "GDWeave/core/GDWeave.dll",
                "GDWeave/mods/.keep",
                "winmm.dll"
            ]
        );
        let no_core = zip_of(&[("manifest.json", "{}"), ("winmm.dll", "p")]);
        assert!(plan_bytes(&no_core, "NotNet-GDWeave", &webfishing, Some(&entry)).is_err());

        // The mod's folder, wherever it is in the zip; Thunderstore's own files left out.
        for prefix in ["GDWeave/mods/", "", "stuff/"] {
            let zip = zip_of(&[
                ("manifest.json", "{}"),
                ("icon.png", "i"),
                (&format!("{prefix}Lure/manifest.json"), "{\"Id\":\"Lure\"}"),
                (&format!("{prefix}Lure/Lure.dll"), "d"),
                (&format!("{prefix}Lure/assets/a.pck"), "p"),
            ]);
            let out = plan_bytes(&zip, "Sulayre-Lure", &webfishing, None).unwrap();
            assert_eq!(
                keys(&out),
                [
                    "GDWeave/mods/Lure/Lure.dll",
                    "GDWeave/mods/Lure/assets/a.pck",
                    "GDWeave/mods/Lure/manifest.json",
                ],
                "{prefix}"
            );
        }
        let none = zip_of(&[("manifest.json", "{}"), ("Lure.dll", "d")]);
        assert!(plan_bytes(&none, "Sulayre-Lure", &webfishing, None).is_err());
    }

    #[test]
    fn unsafe_paths_are_refused() {
        let zip = zip_of(&[("../evil.dll", "x")]);
        assert!(plan_bytes(&zip, "A-B", &rules(), None).is_err());
    }
}
