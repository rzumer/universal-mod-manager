//! Moving the data folder. Its usual place (`%APPDATA%\umm`) is on the system drive, which
//! fills up, and hard links (how mods are deployed without copying) only work on the drive the
//! game is on. A moved folder is recorded in the usual place, in [`LOCATION_FILE`], which is
//! all that stays there.

use crate::fsutil::IoCtx;
use crate::{read_toml, write_toml, Result, StoreError};
use std::fs;
use std::path::{Path, PathBuf};

/// In the usual data folder: where the data folder was moved to.
pub const LOCATION_FILE: &str = "data-folder.toml";

#[derive(serde::Serialize, serde::Deserialize)]
struct Location {
    path: PathBuf,
}

/// Where the data folder was moved to, as recorded in `base` (its usual place), if it was.
pub fn moved_to(base: &Path) -> Result<Option<PathBuf>> {
    let file = base.join(LOCATION_FILE);
    if !file.is_file() {
        return Ok(None);
    }
    Ok(Some(read_toml::<Location>(&file)?.path))
}

fn err(message: impl Into<String>) -> StoreError {
    StoreError::Relocate(message.into())
}

/// Whether a folder holds anything but the record of a moved data folder.
fn has_content(dir: &Path) -> Result<bool> {
    if !dir.exists() {
        return Ok(false);
    }
    let rd = fs::read_dir(dir).ctx(|| format!("reading {}", dir.display()))?;
    Ok(rd
        .filter_map(|e| e.ok())
        .any(|e| e.file_name() != LOCATION_FILE))
}

/// Moves the data folder `from` to `to`, recording where it went in `base`, the usual data
/// folder (or forgetting it, moved back there). A folder with something in it gets the data in
/// a `umm` folder inside it. Returns the data folder's new place.
///
/// The data is complete in one place at every step: copied, then recorded as moved, and only
/// then removed from where it was. Within one drive, the folder is just renamed.
pub fn relocate(from: &Path, to: &Path, base: &Path) -> Result<PathBuf> {
    if !to.is_absolute() {
        return Err(err(format!("{} is not a full path", to.display())));
    }
    let mut target = to.to_path_buf();
    if has_content(&target)? {
        target = target.join("umm");
        if has_content(&target)? {
            return Err(err(format!(
                "{} already has files in it; pick an empty folder",
                target.display()
            )));
        }
    }
    let from = fs::canonicalize(from).ctx(|| format!("reading {}", from.display()))?;
    // Compared as written once resolved (the target may not exist yet: its nearest parent
    // that does).
    let resolved = resolve(&target)?;
    if resolved == from {
        return Err(err("the data folder is already there"));
    }
    if resolved.starts_with(&from) || from.starts_with(&resolved) {
        return Err(err(format!(
            "{} and the data folder {} are inside one another",
            target.display(),
            from.display()
        )));
    }
    let base_resolved = resolve(base)?;
    let back_home = resolved == base_resolved;

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).ctx(|| format!("creating {}", parent.display()))?;
    }
    // An empty folder (checked above) makes way, so the data folder can be renamed into place.
    if target.exists() && !back_home {
        let _ = fs::remove_dir(&target);
    }
    if !target.exists() && fs::rename(&from, &target).is_ok() {
        // Renamed whole (one drive). The usual folder went with it if it was the data folder.
        record(base, &target, back_home)?;
        return Ok(target);
    }
    if let Err(e) = copy_tree(&from, &target) {
        // The data stays where it was; the partial copy goes.
        let _ = fs::remove_dir_all(&target);
        return Err(e);
    }
    record(base, &target, back_home)?;
    // Only now is the old copy removed (but for the record, when it was the usual folder).
    let rd = fs::read_dir(&from).ctx(|| format!("reading {}", from.display()))?;
    for e in rd.filter_map(|e| e.ok()) {
        if from == base_resolved && e.file_name() == LOCATION_FILE {
            continue;
        }
        let p = e.path();
        let removed = if e.file_type().is_ok_and(|t| t.is_dir()) {
            fs::remove_dir_all(&p)
        } else {
            fs::remove_file(&p)
        };
        removed.ctx(|| format!("removing the old copy at {}", p.display()))?;
    }
    if from != base_resolved {
        let _ = fs::remove_dir(&from);
    }
    Ok(target)
}

/// A path with its existing part resolved (symlinks, `..`, letter case on Windows).
fn resolve(p: &Path) -> Result<PathBuf> {
    let mut rest = Vec::new();
    let mut cur = p.to_path_buf();
    loop {
        if let Ok(c) = fs::canonicalize(&cur) {
            return Ok(rest
                .into_iter()
                .rev()
                .fold(c, |acc: PathBuf, n| acc.join(n)));
        }
        match (cur.file_name().map(|n| n.to_os_string()), cur.parent()) {
            (Some(n), Some(parent)) => {
                rest.push(n);
                cur = parent.to_path_buf();
            }
            _ => return Ok(p.to_path_buf()),
        }
    }
}

/// Records the data folder's new place in the usual one, or forgets it when back there.
fn record(base: &Path, target: &Path, back_home: bool) -> Result<()> {
    let file = base.join(LOCATION_FILE);
    if back_home {
        if file.exists() {
            fs::remove_file(&file).ctx(|| format!("removing {}", file.display()))?;
        }
        return Ok(());
    }
    fs::create_dir_all(base).ctx(|| format!("creating {}", base.display()))?;
    write_toml(
        &file,
        &Location {
            path: target.to_path_buf(),
        },
    )
}

/// Copies a folder's contents into `to`, checking each file's size. The record of a moved
/// data folder is left out.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to).ctx(|| format!("creating {}", to.display()))?;
    for entry in walkdir::WalkDir::new(from).min_depth(1).follow_links(false) {
        let entry = entry.map_err(|e| {
            StoreError::Io(crate::IoError {
                context: format!("reading {}", from.display()),
                source: e
                    .into_io_error()
                    .unwrap_or_else(|| std::io::Error::other("walk error")),
            })
        })?;
        let rel = entry.path().strip_prefix(from).unwrap_or(entry.path());
        if entry.depth() == 1 && entry.file_name() == LOCATION_FILE {
            continue;
        }
        let dst = to.join(rel);
        let t = entry.file_type();
        if t.is_dir() {
            fs::create_dir_all(&dst).ctx(|| format!("creating {}", dst.display()))?;
        } else if t.is_file() {
            let n = fs::copy(entry.path(), &dst)
                .ctx(|| format!("copying {} to {}", entry.path().display(), dst.display()))?;
            let want = entry.metadata().map(|m| m.len()).unwrap_or(n);
            if n != want {
                return Err(err(format!(
                    "copying {}: {n} of {want} bytes written",
                    entry.path().display()
                )));
            }
        } else {
            return Err(StoreError::Symlink(entry.path().to_path_buf()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(dir: &Path) {
        fs::create_dir_all(dir.join("games/g/mods/m")).unwrap();
        fs::write(dir.join("umm.toml"), "format = 1\n").unwrap();
        fs::write(dir.join("games/g/mods/m/a.dll"), "dll").unwrap();
    }

    #[test]
    fn moves_away_and_back_recording_where() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("Roaming/umm");
        data(&base);
        // An empty folder: the data goes right in it, renamed (one drive).
        let away = tmp.path().join("D/UMM");
        fs::create_dir_all(&away).unwrap();
        let got = relocate(&base, &away, &base).unwrap();
        assert_eq!(got, away);
        assert_eq!(
            fs::read_to_string(away.join("games/g/mods/m/a.dll")).unwrap(),
            "dll"
        );
        assert_eq!(moved_to(&base).unwrap(), Some(away.clone()));
        let left: Vec<_> = fs::read_dir(&base)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, [LOCATION_FILE]);

        // Back to the usual place, which holds only the record: copied, and forgotten.
        let got = relocate(&away, &base, &base).unwrap();
        assert_eq!(got, base);
        assert!(base.join("games/g/mods/m/a.dll").is_file());
        assert_eq!(moved_to(&base).unwrap(), None);
        assert!(!away.exists());
    }

    #[test]
    fn a_folder_in_use_gets_a_umm_folder_and_nesting_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("umm");
        data(&base);
        let games = tmp.path().join("Games");
        fs::create_dir_all(&games).unwrap();
        fs::write(games.join("other.txt"), "x").unwrap();
        assert_eq!(relocate(&base, &games, &base).unwrap(), games.join("umm"));
        assert!(games.join("umm/umm.toml").is_file());
        assert!(games.join("other.txt").is_file());

        let inside = games.join("umm/games/sub");
        assert!(relocate(&games.join("umm"), &inside, &base).is_err());
        assert!(relocate(&games.join("umm"), &games.join("umm"), &base).is_err());
    }

    #[test]
    fn copying_leaves_out_the_record_and_checks_files() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("from");
        data(&from);
        fs::write(from.join(LOCATION_FILE), "path = 'x'\n").unwrap();
        let to = tmp.path().join("to");
        copy_tree(&from, &to).unwrap();
        assert!(to.join("games/g/mods/m/a.dll").is_file());
        assert!(!to.join(LOCATION_FILE).exists());
    }
}
