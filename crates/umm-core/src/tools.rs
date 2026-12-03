//! Third-party programs UMM downloads itself rather than asking the user to find: one pinned
//! GitHub release each, checked against its SHA-256 and unpacked in the data folder's
//! `tools/<id>/<version>/`. G3MTool and Frosty Mod Manager download the first time they are
//! needed; the others only when the user asks, from a button that says what it is, how big,
//! from where and under which licence ([`Tool::offer`]), which Frosty has too.

use crate::{CoreError, Result, Session};
use sha2::Digest;
use std::fs;
use std::path::{Path, PathBuf};
use umm_store::fsutil::IoCtx;

/// A release's archive for one platform: its file name, SHA-256 and size in bytes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Asset {
    pub file: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// A program UMM can download: a release of a GitHub repository, holding a zip for this
/// platform with the program somewhere in it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pinned {
    /// Its folder under `tools/`.
    pub id: &'static str,
    pub name: &'static str,
    /// `owner/name` on GitHub.
    pub repo: &'static str,
    /// The release's tag.
    pub release: &'static str,
    /// The version it is kept under, and shown.
    pub version: &'static str,
    pub licence: &'static str,
    /// This platform's archive, when the release has one.
    pub asset: Option<Asset>,
    /// The program's file name in the archive.
    pub exe: &'static str,
}

impl Pinned {
    fn dir(&self, data_root: &Path) -> PathBuf {
        data_root.join("tools").join(self.id).join(self.version)
    }

    fn url(&self, asset: &Asset) -> String {
        format!(
            "https://github.com/{}/releases/download/{}/{}",
            self.repo, self.release, asset.file
        )
    }

    /// The program, when this version has been downloaded.
    pub fn installed(&self, data_root: &Path) -> Option<PathBuf> {
        find_exe(&self.dir(data_root), self.exe)
    }
}

/// The program in an unpacked release, wherever the archive put it.
fn find_exe(dir: &Path, exe: &str) -> Option<PathBuf> {
    walkdir::WalkDir::new(dir)
        .max_depth(3)
        .into_iter()
        .flatten()
        .find(|e| {
            e.file_type().is_file() && e.file_name().to_string_lossy().eq_ignore_ascii_case(exe)
        })
        .map(|e| e.into_path())
}

pub(crate) fn sha256_file(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut f = fs::File::open(path).ctx(|| format!("opening {}", path.display()))?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f
            .read(&mut buf)
            .ctx(|| format!("reading {}", path.display()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
        s
    }))
}

/// A program the user can have UMM download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// WeiDU, for Infinity Engine mods that come without their installer.
    Weidu,
    /// me3 (Mod Engine 3), for FromSoftware games.
    Me3,
    /// Frosty Mod Manager, which applies Frosty mods for Frostbite games.
    Frosty,
}

/// What the download button says of a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOffer {
    pub name: String,
    pub version: String,
    /// Bytes.
    pub size: u64,
    pub licence: String,
    /// The project's page.
    pub source: String,
    /// It has been downloaded already.
    pub installed: bool,
}

impl Tool {
    pub fn from_id(id: &str) -> Option<Tool> {
        match id {
            "weidu" => Some(Tool::Weidu),
            "me3" => Some(Tool::Me3),
            "frosty" => Some(Tool::Frosty),
            _ => None,
        }
    }

    /// Its name between UMM's parts: the reverse of [`Tool::from_id`].
    pub fn id(self) -> &'static str {
        self.pinned().id
    }

    /// Its name, as shown.
    pub fn name(self) -> &'static str {
        self.pinned().name
    }

    /// Its project's releases page, where to get it by hand.
    pub fn releases_page(self) -> String {
        format!("https://github.com/{}/releases", self.pinned().repo)
    }

    /// Whether UMM can download it for this system.
    pub fn downloadable(self) -> bool {
        self.pinned().asset.is_some()
    }

    /// Whether the user can point UMM at a copy of their own (`me3` is found where its
    /// installer puts it instead).
    pub fn choosable(self) -> bool {
        matches!(self, Tool::Weidu | Tool::Frosty)
    }

    /// Every tool, for the interface.
    pub const ALL: [Tool; 3] = [Tool::Weidu, Tool::Me3, Tool::Frosty];

    pub(crate) fn pinned(self) -> Pinned {
        match self {
            Tool::Weidu => crate::patching::weidu::WEIDU_RELEASE,
            Tool::Me3 => crate::loaders::me3::ME3,
            Tool::Frosty => crate::frosty::FROSTY,
        }
    }
}

impl Session {
    /// What downloading `tool` means, or `None` when it has no build for this system.
    pub fn tool_offer(&self, tool: Tool) -> Option<ToolOffer> {
        let p = tool.pinned();
        let asset = p.asset?;
        Some(ToolOffer {
            name: p.name.into(),
            version: p.version.into(),
            size: asset.size,
            licence: p.licence.into(),
            source: format!("https://github.com/{}", p.repo),
            installed: p.installed(self.data.root()).is_some(),
        })
    }

    /// Downloads `tool` (when it is not already), at the user's request. Returns its program.
    pub fn download_tool(&self, tool: Tool, progress: &mut dyn FnMut(&str)) -> Result<PathBuf> {
        self.pinned_tool(&tool.pinned(), progress)
    }

    /// `p`'s program, downloaded and checked against its checksum the first time.
    pub(crate) fn pinned_tool(
        &self,
        p: &Pinned,
        progress: &mut dyn FnMut(&str),
    ) -> Result<PathBuf> {
        let name = p.name;
        let dir = p.dir(self.data.root());
        if let Some(exe) = find_exe(&dir, p.exe) {
            return Ok(exe);
        }
        let asset = p.asset.ok_or_else(|| {
            CoreError::Invalid(format!("{name} has no build for this kind of computer"))
        })?;
        let parent = dir.parent().expect("under tools");
        fs::create_dir_all(parent).ctx(|| format!("creating {}", parent.display()))?;
        let zip = parent.join(format!("{}.part", asset.file));
        let url = p.url(&asset);
        progress(&format!("Downloading {name} {}", p.version));
        self.http()
            .download(&url, &zip, &mut |_, _| {})
            .map_err(|e| {
                CoreError::Invalid(format!("could not download {name} ({url}): {}", e.message))
            })?;
        let got = sha256_file(&zip)?;
        if got != asset.sha256 {
            let _ = fs::remove_file(&zip);
            return Err(CoreError::Invalid(format!(
                "the {name} download does not match its checksum (got {got}, expected {}); try again",
                asset.sha256
            )));
        }
        let staging = parent.join(format!("{}.part", p.version));
        let _ = fs::remove_dir_all(&staging);
        let unpacked = umm_store::extract_zip(&zip, &staging);
        let _ = fs::remove_file(&zip);
        unpacked?;
        let Some(exe) = find_exe(&staging, p.exe) else {
            let _ = fs::remove_dir_all(&staging);
            return Err(CoreError::Invalid(format!(
                "the {name} download has no {}",
                p.exe
            )));
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&exe, fs::Permissions::from_mode(0o755));
        }
        #[cfg(not(unix))]
        let _ = exe;
        let _ = fs::remove_dir_all(&dir);
        fs::rename(&staging, &dir).ctx(|| format!("moving {name} into {}", dir.display()))?;
        find_exe(&dir, p.exe)
            .ok_or_else(|| CoreError::Invalid(format!("{name}'s {} went missing", p.exe)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::Arc;
    use umm_sources::net::FakeHttp;

    const URL: &str = "https://github.com/someone/tool/releases/download/v1/tool.zip";

    fn zip_with(path: &str, body: &[u8]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut out);
        z.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(body).unwrap();
        z.finish().unwrap();
        out.into_inner()
    }

    fn sha(bytes: &[u8]) -> String {
        sha2::Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn pinned(sha256: &'static str) -> Pinned {
        Pinned {
            id: "tool",
            name: "Tool",
            repo: "someone/tool",
            release: "v1",
            version: "1.0",
            licence: "MIT",
            asset: Some(Asset {
                file: "tool.zip",
                sha256,
                size: 1,
            }),
            exe: "tool.exe",
        }
    }

    fn session(http: FakeHttp) -> (tempfile::TempDir, Session) {
        let root = tempfile::tempdir().unwrap();
        let s = Session::open_with(Some(root.path().to_path_buf()), Arc::new(http)).unwrap();
        (root, s)
    }

    #[test]
    fn downloads_checks_and_keeps_a_tool() {
        let zip = zip_with("Tool/bin/tool.exe", b"program");
        let sum: &'static str = Box::leak(sha(&zip).into_boxed_str());
        let (root, s) = session(FakeHttp::default().with(URL, zip));
        let p = pinned(sum);
        assert!(p.installed(root.path()).is_none());
        let exe = s.pinned_tool(&p, &mut |_| {}).unwrap();
        assert_eq!(exe, root.path().join("tools/tool/1.0/Tool/bin/tool.exe"));
        assert_eq!(fs::read(&exe).unwrap(), b"program");
        assert_eq!(p.installed(root.path()), Some(exe));
        let left: Vec<_> = fs::read_dir(root.path().join("tools/tool"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, vec!["1.0"]);
    }

    #[test]
    fn refuses_a_download_that_does_not_match() {
        let zip = zip_with("tool.exe", b"program");
        let (root, s) = session(FakeHttp::default().with(URL, zip));
        let p = pinned("00");
        let err = s.pinned_tool(&p, &mut |_| {}).unwrap_err().to_string();
        assert!(err.contains("does not match its checksum"), "{err}");
        assert!(p.installed(root.path()).is_none());
        assert_eq!(
            fs::read_dir(root.path().join("tools/tool"))
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn refuses_an_archive_without_the_program() {
        let zip = zip_with("readme.txt", b"hello");
        let sum: &'static str = Box::leak(sha(&zip).into_boxed_str());
        let (root, s) = session(FakeHttp::default().with(URL, zip));
        let err = s
            .pinned_tool(&pinned(sum), &mut |_| {})
            .unwrap_err()
            .to_string();
        assert!(err.contains("has no tool.exe"), "{err}");
        assert_eq!(
            fs::read_dir(root.path().join("tools/tool"))
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn every_offered_tool_names_its_release() {
        for t in [Tool::Weidu, Tool::Me3, Tool::Frosty] {
            let p = t.pinned();
            assert_eq!(Tool::from_id(p.id), Some(t));
            if let Some(a) = p.asset {
                assert_eq!(a.sha256.len(), 64);
                assert!(a.size > 0);
            }
        }
    }
}
