//! Small filesystem helpers shared by the store and the deployment engine.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// An I/O error with a note of what was being done, so messages name the file involved.
#[derive(Debug, thiserror::Error)]
#[error("{context}: {source}")]
pub struct IoError {
    pub context: String,
    #[source]
    pub source: io::Error,
}

pub trait IoCtx<T> {
    fn ctx<F: FnOnce() -> String>(self, f: F) -> Result<T, IoError>;
}

impl<T> IoCtx<T> for io::Result<T> {
    fn ctx<F: FnOnce() -> String>(self, f: F) -> Result<T, IoError> {
        self.map_err(|source| IoError {
            context: f(),
            source,
        })
    }
}

pub fn io_err(source: io::Error, context: impl Into<String>) -> IoError {
    IoError {
        context: context.into(),
        source,
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Renames the folder `from` (a mod's folder, or a part of one) to `to`, which must not exist.
/// On Windows, no folder can be renamed while a program has something inside it open, as an
/// Explorer window has the folder it shows. Its files can still be moved one by one, and its
/// folders removed (Explorer allows that), so that is done instead. Only a file that another
/// program really has locked stops it: then everything is put back as it was, and the error
/// says what is in the way.
pub fn rename_dir(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    match fs::rename(from, to) {
        Err(e) if cfg!(windows) && in_use(&e) && from.is_dir() && !to.exists() => {
            let mut moved = Vec::new();
            match move_files(from, to, &mut moved) {
                Ok(()) => {
                    remove_dirs(from);
                    Ok(())
                }
                Err(_) => {
                    for (was, now) in moved.iter().rev() {
                        let _ = fs::rename(now, was);
                    }
                    remove_dirs(to);
                    Err(io::Error::new(
                        e.kind(),
                        format!(
                            "{e}. Another program has a file or folder in it open. Close it and try again."
                        ),
                    ))
                }
            }
        }
        r => r,
    }
}

/// Whether a failed rename looks like something else had a file open (Windows' access denied,
/// or sharing violation).
fn in_use(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5) | Some(32))
}

/// Moves the files in `from` to the same places under `to`, one by one, noting each one moved.
fn move_files(from: &Path, to: &Path, moved: &mut Vec<(PathBuf, PathBuf)>) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            move_files(&src, &dst, moved)?;
        } else {
            fs::rename(&src, &dst)?;
            moved.push((src, dst));
        }
    }
    Ok(())
}

/// Removes `dir` and the folders in it, deepest first, as far as they are empty.
fn remove_dirs(dir: &Path) {
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                remove_dirs(&entry.path());
            }
        }
    }
    let _ = fs::remove_dir(dir);
}

/// The space free for this user on the drive holding `path` (an existing file or folder), in
/// bytes; `None` when the system does not say.
pub fn free_space(path: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0u64;
        // SAFETY: a NUL-terminated path, and a pointer to a u64 for the one answer asked for.
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(free)
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: a NUL-terminated path, and a statvfs for the answer.
        if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
            return None;
        }
        // The fields' types differ between systems: a plain u64 on 64-bit Linux.
        #[allow(clippy::unnecessary_cast)]
        let free = (st.f_bavail as u64).saturating_mul(st.f_frsize as u64);
        Some(free)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = path;
        None
    }
}

/// Refuses to go on when the drive holding `path` has less than `need` bytes free, with a
/// message saying what for (`what`). Goes on when the system does not say.
pub fn check_space(path: &Path, need: u64, what: &str) -> io::Result<()> {
    // Some room left over: the file system's own, and files rounded up to its blocks.
    let need = need.saturating_add(need / 20).saturating_add(16 << 20);
    match free_space(path) {
        Some(free) if free < need => {
            let mb = |n: u64| n.div_ceil(1 << 20);
            Err(io::Error::new(
                io::ErrorKind::StorageFull,
                format!(
                    "not enough free space for {what}: it needs about {} MB, and the drive of {} has {} MB free",
                    mb(need),
                    path.display(),
                    mb(free)
                ),
            ))
        }
        _ => Ok(()),
    }
}

/// When a file was last changed, as time since the Unix epoch: zero when the system does not
/// say.
pub fn modified(meta: &fs::Metadata) -> std::time::Duration {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_default()
}

/// A JSON file's value: `None` when it is missing or does not read as one.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
}

/// Writes `value` to `path` as indented JSON (see [`write_atomic`]).
pub fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), IoError> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| io_err(io::Error::other(e), format!("writing {}", path.display())))?;
    write_atomic(path, &bytes).ctx(|| format!("writing {}", path.display()))
}

pub fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}", std::process::id())
}

/// BLAKE3 hash of a file's contents, as `b3:<hex>`.
pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("b3:{}", h.finalize().to_hex()))
}

/// Writes a file so that readers see either the old or the new contents, never a mix:
/// write a temporary sibling, flush it to disk, then rename it over the target.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", unique_suffix()));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

pub fn clear_readonly(path: &Path) -> io::Result<()> {
    let meta = fs::metadata(path)?;
    let mut perms = meta.permissions();
    if perms.readonly() {
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(path, perms)?;
    }
    Ok(())
}

/// Removes a file, clearing the read-only flag first if Windows refuses.
pub fn remove_file_force(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            clear_readonly(path)?;
            fs::remove_file(path)
        }
        r => r,
    }
}

/// Moves a file, creating the destination's parent folders. Falls back to copy-then-delete
/// when a rename is impossible (different drives).
pub fn move_file(src: &Path, dst: &Path) -> io::Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(rename_err) => {
            if !src.is_file() {
                return Err(rename_err);
            }
            fs::copy(src, dst)?;
            remove_file_force(src)
        }
    }
}

/// Removes every empty folder under `root`, deepest first, then `root` itself if empty.
/// Non-empty folders are left alone.
pub fn remove_empty_dirs(root: &Path) {
    if !root.is_dir() {
        return;
    }
    let dirs: Vec<PathBuf> = walkdir::WalkDir::new(root)
        .contents_first(true)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.into_path())
        .collect();
    for d in dirs {
        let _ = fs::remove_dir(&d);
    }
}

/// True if `dir` does not exist or holds no entries.
pub fn dir_is_empty(dir: &Path) -> io::Result<bool> {
    match fs::read_dir(dir) {
        Ok(mut it) => Ok(it.next().is_none()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
    }
}

pub fn count_files(dir: &Path) -> usize {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drive's free space is known, and more than it has is refused with what for.
    #[test]
    fn refuses_what_the_drive_cannot_hold() {
        let tmp = tempfile::tempdir().unwrap();
        let free = free_space(tmp.path()).expect("the system says");
        assert!(free > 0);
        check_space(tmp.path(), 1, "a small file").unwrap();
        let e = check_space(tmp.path(), free, "Big_Pack 1.0").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::StorageFull);
        assert!(
            e.to_string()
                .contains("not enough free space for Big_Pack 1.0"),
            "{e}"
        );
    }

    #[test]
    fn renames_a_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("files");
        fs::create_dir_all(from.join("sub")).unwrap();
        fs::write(from.join("sub").join("a.dll"), b"x").unwrap();
        rename_dir(&from, tmp.path().join("moved")).unwrap();
        assert!(tmp.path().join("moved/sub/a.dll").is_file());
    }

    /// A folder open as Explorer opens the one it shows (listing it, letting others write and
    /// delete).
    #[cfg(windows)]
    fn open_like_explorer(dir: &Path) -> File {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .access_mode(0x1) // FILE_LIST_DIRECTORY
            .share_mode(0x7) // read, write, delete
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS, to open a folder
            .open(dir)
            .unwrap()
    }

    /// Windows refuses to rename a folder while Explorer shows one inside it: its files are
    /// moved one by one instead, and the folders it leaves removed.
    #[cfg(windows)]
    #[test]
    fn moves_a_folder_explorer_has_open_inside() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("mod").join("files");
        let shown = from.join("BepInEx").join("plugins").join("Some");
        fs::create_dir_all(&shown).unwrap();
        fs::write(shown.join("a.dll"), b"x").unwrap();
        fs::write(from.join("readme.txt"), b"r").unwrap();
        fs::create_dir_all(from.join("empty")).unwrap();
        let explorer = open_like_explorer(&shown);
        assert!(fs::rename(&from, tmp.path().join("plain")).is_err());

        let to = tmp.path().join("aside").join("files");
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        rename_dir(&from, &to).unwrap();
        assert!(to.join("BepInEx/plugins/Some/a.dll").is_file());
        assert!(to.join("readme.txt").is_file());
        assert!(to.join("empty").is_dir());
        assert!(!from.exists());
        // The folder that held it can be renamed again, Explorer still open.
        fs::rename(tmp.path().join("mod"), tmp.path().join("mod2")).unwrap();
        drop(explorer);
    }

    /// A file another program has locked stops it: everything is put back, and the error says
    /// what is in the way.
    #[cfg(windows)]
    #[test]
    fn puts_everything_back_when_a_file_is_locked() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("files");
        fs::create_dir_all(from.join("a")).unwrap();
        fs::create_dir_all(from.join("b")).unwrap();
        fs::write(from.join("a").join("one.dll"), b"1").unwrap();
        fs::write(from.join("b").join("two.dll"), b"2").unwrap();
        // Open as most programs open a file: others may read it, not move it (Rust's own
        // `File::open` lets others delete it too).
        use std::os::windows::fs::OpenOptionsExt;
        let _locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1)
            .open(from.join("b").join("two.dll"))
            .unwrap();
        let to = tmp.path().join("moved");
        let err = rename_dir(&from, &to).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert!(err.to_string().contains("Another program"), "{err}");
        assert!(from.join("a").join("one.dll").is_file());
        assert!(from.join("b").join("two.dll").is_file());
        assert!(!to.exists());
    }
}
