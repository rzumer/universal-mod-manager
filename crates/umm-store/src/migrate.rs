//! Upgrading a data folder written in an older format, one format at a time.
//!
//! Before the first step, UMM copies the folder's own records (game definitions, mod
//! records, profiles, journals and the like, but not mods' files, backups or caches) to
//! `migration-backups/format-<n>/`. After each step the folder's format file says the format
//! it is now in, so an upgrade cut short (a crash, a full disk) goes on from there the next
//! time. An older UMM refuses the upgraded folder; the copy lets the user go back to it.
//!
//! Adding a format: raise [`crate::DATA_FORMAT`], add its step to [`MIGRATIONS`], and freeze a
//! fixture of the format before it (see `crates/umm-core/tests/format_v1.rs`). A step must be
//! safe to run again on a folder it already changed in part, and must upgrade a deployment's
//! journal too, so that a crash before the upgrade can still be undone after it.

use crate::fsutil::IoCtx;
use crate::{read_toml, write_toml, FormatFile, Result, StoreError, FORMAT_FILE};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// One format's upgrade to the next.
pub struct Migration {
    /// The format it upgrades from, to the next one.
    pub from: u32,
    /// What it changes, for the user.
    pub what: &'static str,
    pub run: fn(&Path) -> Result<()>,
}

/// Every step, oldest first. Format 1 is the first format, so there are none yet.
pub static MIGRATIONS: &[Migration] = &[];

/// Where the copy made before upgrading from `from` goes.
pub const BACKUPS_DIR: &str = "migration-backups";

/// Folders not copied before an upgrade: mods' files and pinned versions, the game files UMM
/// keeps aside while deployed, and what UMM makes again on its own.
const NOT_COPIED: &[&str] = &[
    "files",
    "versions",
    "backups",
    "quarantine",
    ".staging",
    "runtime",
    "generated",
    "updates",
    "downloads",
    "cache",
    BACKUPS_DIR,
];
/// Files larger than this are not records: they are not copied.
const MAX_COPIED: u64 = 4 << 20;

/// What an upgrade did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upgrade {
    pub from: u32,
    pub to: u32,
    /// What each step changed.
    pub changes: Vec<&'static str>,
    /// The copy of the folder's records from before it.
    pub backup: PathBuf,
}

/// Upgrades the data folder at `root` from format `from` to `to` with `steps`.
pub fn migrate(root: &Path, from: u32, to: u32, steps: &[Migration]) -> Result<Upgrade> {
    // Every step must be there before anything changes.
    let chain: Vec<&Migration> = (from..to)
        .map(|f| {
            steps
                .iter()
                .find(|m| m.from == f)
                .ok_or(StoreError::UnknownFormat(from))
        })
        .collect::<Result<_>>()?;
    let backup = root.join(BACKUPS_DIR).join(format!("format-{from}"));
    if !backup.exists() {
        back_up(root, &backup)?;
    }
    let marker = root.join(FORMAT_FILE);
    let mut changes = Vec::new();
    for m in chain {
        (m.run)(root).map_err(|e| StoreError::Migration {
            from: m.from,
            message: format!(
                "{e}. The data folder stays in format {}; its records from before are in {}",
                m.from,
                backup.display()
            ),
        })?;
        write_toml(&marker, &FormatFile { format: m.from + 1 })?;
        changes.push(m.what);
    }
    Ok(Upgrade {
        from,
        to,
        changes,
        backup,
    })
}

/// Copies the folder's records into `dest`, through a temporary folder so that a copy cut
/// short is not taken for a whole one.
fn back_up(root: &Path, dest: &Path) -> Result<()> {
    let tmp = dest.with_extension("part");
    if tmp.exists() {
        fs::remove_dir_all(&tmp).ctx(|| format!("removing {}", tmp.display()))?;
    }
    let walk = WalkDir::new(root).into_iter().filter_entry(|e| {
        // A game's own folder is copied whatever its id.
        let game = e.depth() == 2
            && e.path()
                .parent()
                .and_then(|p| p.file_name())
                .is_some_and(|n| n == "games");
        e.depth() == 0
            || game
            || !(e.file_type().is_dir()
                && NOT_COPIED
                    .iter()
                    .any(|n| e.file_name().to_string_lossy().eq_ignore_ascii_case(n)))
    });
    for entry in walk {
        let entry = entry.map_err(|e| StoreError::Migration {
            from: 0,
            message: format!("copying the data folder's records: {e}"),
        })?;
        if !entry.file_type().is_file() || entry.metadata().map_or(true, |m| m.len() > MAX_COPIED) {
            continue;
        }
        let rel = entry.path().strip_prefix(root).unwrap_or(entry.path());
        let out = tmp.join(rel);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).ctx(|| format!("creating {}", parent.display()))?;
        }
        fs::copy(entry.path(), &out).ctx(|| format!("copying {}", entry.path().display()))?;
    }
    fs::create_dir_all(&tmp).ctx(|| format!("creating {}", tmp.display()))?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).ctx(|| format!("creating {}", parent.display()))?;
    }
    fs::rename(&tmp, dest).ctx(|| format!("moving {}", tmp.display()))?;
    Ok(())
}

/// The format the folder at `root` says it is in (1 for a folder from before the format
/// file).
pub fn format_of(root: &Path) -> Result<u32> {
    let marker = root.join(FORMAT_FILE);
    if marker.is_file() {
        Ok(read_toml::<FormatFile>(&marker)?.format)
    } else {
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rename_profiles(root: &Path) -> Result<()> {
        let games = root.join("games");
        for g in fs::read_dir(&games).unwrap().flatten() {
            let old = g.path().join("profiles");
            if old.exists() {
                fs::rename(&old, g.path().join("loadouts")).unwrap();
            }
        }
        Ok(())
    }

    fn mark(root: &Path) -> Result<()> {
        fs::write(root.join("step2"), "done").unwrap();
        Ok(())
    }

    fn fail(_: &Path) -> Result<()> {
        Err(StoreError::InvalidId("x".into()))
    }

    const STEPS: &[Migration] = &[
        Migration {
            from: 1,
            what: "profiles are loadouts",
            run: rename_profiles,
        },
        Migration {
            from: 2,
            what: "a marker",
            run: mark,
        },
    ];

    fn folder() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let g = tmp.path().join("games/g");
        fs::create_dir_all(g.join("profiles")).unwrap();
        fs::write(g.join("profiles/Default.toml"), "mods = []").unwrap();
        fs::create_dir_all(g.join("mods/m/files")).unwrap();
        fs::write(g.join("mods/m/mod.toml"), "id = \"m\"").unwrap();
        fs::write(g.join("mods/m/files/big.pak"), "mod file").unwrap();
        fs::write(tmp.path().join(FORMAT_FILE), "format = 1\n").unwrap();
        tmp
    }

    #[test]
    fn an_upgrade_runs_each_step_after_copying_the_records() {
        let tmp = folder();
        let root = tmp.path();
        let up = migrate(root, 1, 3, STEPS).unwrap();
        assert_eq!(up.changes, ["profiles are loadouts", "a marker"]);
        assert_eq!(format_of(root).unwrap(), 3);
        assert!(root.join("games/g/loadouts/Default.toml").is_file());
        // The records as they were, without mods' files.
        let b = &up.backup;
        assert!(b.join("games/g/profiles/Default.toml").is_file());
        assert!(b.join("games/g/mods/m/mod.toml").is_file());
        assert!(!b.join("games/g/mods/m/files").exists());
        assert_eq!(
            fs::read_to_string(b.join(FORMAT_FILE)).unwrap(),
            "format = 1\n"
        );
    }

    #[test]
    fn an_upgrade_cut_short_goes_on_from_the_last_step_done() {
        let tmp = folder();
        let root = tmp.path();
        let broken = [
            Migration {
                from: 1,
                what: "first",
                run: rename_profiles,
            },
            Migration {
                from: 2,
                what: "fails",
                run: fail,
            },
        ];
        let e = migrate(root, 1, 3, &broken).unwrap_err();
        assert!(e.to_string().contains("stays in format 2"), "{e}");
        assert_eq!(format_of(root).unwrap(), 2);
        // Next time: from format 2, the copy from before the upgrade kept.
        let up = migrate(root, 2, 3, STEPS).unwrap();
        assert_eq!(up.changes, ["a marker"]);
        assert!(root
            .join(BACKUPS_DIR)
            .join("format-1/games/g/profiles")
            .is_dir());
    }

    #[test]
    fn a_missing_step_changes_nothing() {
        let tmp = folder();
        let e = migrate(tmp.path(), 1, 4, STEPS).unwrap_err();
        assert!(matches!(e, StoreError::UnknownFormat(1)), "{e}");
        assert_eq!(format_of(tmp.path()).unwrap(), 1);
        assert!(!tmp.path().join(BACKUPS_DIR).exists());
    }
}
