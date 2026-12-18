//! UMM's own updates: the latest release on GitHub, its installer for this system, downloaded
//! and checked against the SHA-256 digest GitHub gives for it.

use crate::{CoreError, Result};
use serde::Deserialize;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use umm_sources::net::{Http, Progress};
use umm_store::fsutil::IoCtx;

/// UMM's recent releases, pre-releases included, newest first.
pub const RELEASES_LIST: &str =
    "https://api.github.com/repos/rzumer/universal-mod-manager/releases?per_page=20";
/// The version running.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// A release newer than the one running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// What changed since the version running: the notes of every release newer than it, the
    /// newest first.
    pub notes: Vec<Notes>,
    /// Its page on GitHub.
    pub page: String,
    /// Its installer for this system, when it has one UMM can run.
    pub installer: Option<Installer>,
}

/// What one release changed, as it says (Markdown).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notes {
    pub version: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installer {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// `sha256:<hex>`, as GitHub records it, when it does.
    pub digest: Option<String>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// A version's numbers (`v1.2.3`, `1.2`), and whether it is a pre-release (`-beta.1`).
fn parse_version(v: &str) -> Option<(Vec<u64>, bool)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match v.split_once(['-', '+']) {
        Some((c, rest)) => (c, !rest.is_empty() && v.contains('-')),
        None => (v, false),
    };
    let nums: Option<Vec<u64>> = core.split('.').map(|n| n.parse().ok()).collect();
    nums.filter(|n| !n.is_empty()).map(|n| (n, pre))
}

/// Compares two versions; `None` when either is not one.
pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    let (mut x, xp) = parse_version(a)?;
    let (mut y, yp) = parse_version(b)?;
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    // A pre-release comes before its release.
    Some(x.cmp(&y).then(yp.cmp(&xp)))
}

/// How the installer that comes with its own WebView2 Runtime ends, which a release may have
/// beside the usual one. A build from it updates with it, and the usual build with the usual one.
pub const WEBVIEW2_SETUP_END: &str = "-webview2-setup.exe";

/// The installer UMM can run for this system among a release's files: NSIS's, else the MSI,
/// on Windows; none elsewhere (Linux packages are updated by their package manager, or the
/// AppImage by hand). With `webview2`, for a build that comes with its own WebView2: only the
/// installer that brings it too, as one without would leave UMM with no window.
fn pick_installer(assets: &[ApiAsset], webview2: bool) -> Option<&ApiAsset> {
    if !cfg!(windows) {
        return None;
    }
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    let ours = |a: &&ApiAsset| a.name.to_lowercase().contains(arch);
    let by_end = |end: &str| {
        let candidates: Vec<&ApiAsset> = assets
            .iter()
            .filter(|a| {
                let name = a.name.to_lowercase();
                name.ends_with(end) && name.ends_with(WEBVIEW2_SETUP_END) == webview2
            })
            .collect();
        candidates
            .iter()
            .copied()
            .find(ours)
            .or_else(|| candidates.first().copied())
    };
    by_end("-setup.exe").or_else(|| by_end(".msi"))
}

/// GitHub's API, `None` for a 404 (no release published yet).
fn github(http: &dyn Http, url: &str) -> Result<Option<Vec<u8>>> {
    match http.get_with(
        url,
        &[
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ],
    ) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.status == Some(404) => Ok(None),
        Err(e) => Err(CoreError::Invalid(format!("checking for updates: {e}"))),
    }
}

/// The latest release, when it is newer than `current`, with the notes of every release
/// since `current` (one skipped or missed is in them too). With `prerelease`, pre-releases
/// count too: the newest of UMM's recent releases, a pre-release or not. `webview2` is for a
/// build that comes with its own WebView2 Runtime (see [`pick_installer`]).
pub fn check(
    http: &dyn Http,
    current: &str,
    prerelease: bool,
    webview2: bool,
) -> Result<Option<Release>> {
    let Some(body) = github(http, RELEASES_LIST)? else {
        return Ok(None);
    };
    let all: Vec<ApiRelease> = serde_json::from_slice(&body)
        .map_err(|e| CoreError::Invalid(format!("reading GitHub's releases: {e}")))?;
    let mut newer: Vec<ApiRelease> = all
        .into_iter()
        .filter(|r| !r.draft && (prerelease || !r.prerelease))
        .filter(|r| compare_versions(&r.tag_name, current) == Some(Ordering::Greater))
        .collect();
    newer.sort_by(|a, b| compare_versions(&b.tag_name, &a.tag_name).unwrap_or(Ordering::Equal));
    let version = |r: &ApiRelease| r.tag_name.trim_start_matches(['v', 'V']).to_string();
    let notes = newer
        .iter()
        .map(|r| Notes {
            version: version(r),
            text: r.body.clone().unwrap_or_default(),
        })
        .collect();
    let Some(r) = newer.into_iter().next() else {
        return Ok(None);
    };
    Ok(Some(Release {
        installer: pick_installer(&r.assets, webview2).map(|a| Installer {
            name: a.name.clone(),
            url: a.browser_download_url.clone(),
            size: a.size,
            digest: a.digest.clone(),
        }),
        version: version(&r),
        notes,
        page: r.html_url,
    }))
}

/// Downloads a release's installer into `dir` and checks it against its digest. A download
/// that does not match is deleted and refused.
pub fn download(
    http: &dyn Http,
    installer: &Installer,
    dir: &Path,
    progress: Progress,
) -> Result<PathBuf> {
    // Its name as GitHub gives it, kept to a plain file name.
    let name: String = installer
        .name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "._- ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    if name.trim_matches('.').is_empty() {
        return Err(CoreError::Invalid(format!(
            "odd installer name \"{}\"",
            installer.name
        )));
    }
    std::fs::create_dir_all(dir).ctx(|| format!("creating {}", dir.display()))?;
    let dest = dir.join(&name);
    http.download(&installer.url, &dest, progress)
        .map_err(|e| CoreError::Invalid(format!("downloading the update: {e}")))?;
    if let Some(digest) = &installer.digest {
        let want = digest
            .strip_prefix("sha256:")
            .ok_or_else(|| CoreError::Invalid(format!("unknown digest \"{digest}\"")))?
            .to_lowercase();
        let got = crate::digest::sha256_file(&dest)?;
        if got != want {
            let _ = std::fs::remove_file(&dest);
            return Err(CoreError::Invalid(
                "the downloaded update does not match the release's checksum; try again".into(),
            ));
        }
    }
    Ok(dest)
}

/// Whether this is a development build, which never updates itself: a debug build, or one
/// run from a Cargo `target` folder (`cargo run`, `cargo tauri dev`, a release build run
/// where it was built). An installed copy, even of one's own build, updates as any other.
pub fn is_dev_build() -> bool {
    cfg!(debug_assertions) || std::env::current_exe().is_ok_and(|e| in_cargo_target(&e))
}

/// Whether an exe is where Cargo builds it: `target/debug/`, `target/release/`, or the same
/// below a target triple (`target/x86_64-pc-windows-msvc/release/`).
fn in_cargo_target(exe: &Path) -> bool {
    let dirs: Vec<String> = exe
        .ancestors()
        .skip(1)
        .take(3)
        .map(|d| {
            d.file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default()
        })
        .collect();
    matches!(dirs.first().map(String::as_str), Some("debug" | "release"))
        && dirs.iter().skip(1).any(|d| d == "target")
}

fn no_updates() -> CoreError {
    CoreError::Invalid(
        "this is a development build (a debug build, or one run from Cargo's target folder): \
         it does not update itself"
            .into(),
    )
}

impl crate::Session {
    /// The latest release of UMM, when it is newer than this one; with `prerelease`, a
    /// pre-release too; with `webview2`, its installer that comes with WebView2 (see
    /// [`WEBVIEW2_SETUP_END`]). Refused in a development build.
    pub fn check_update(&self, prerelease: bool, webview2: bool) -> Result<Option<Release>> {
        if is_dev_build() {
            return Err(no_updates());
        }
        check(self.http(), CURRENT_VERSION, prerelease, webview2)
    }

    /// Downloads a release's installer into the system's temporary folder (`umm-updates`),
    /// checked. UMM cannot delete an installer it starts, as it closes for it to run: there,
    /// the system's own cleanup takes care of it. Refused in a development build.
    pub fn download_update(&self, installer: &Installer, progress: Progress) -> Result<PathBuf> {
        if is_dev_build() {
            return Err(no_updates());
        }
        download(
            self.http(),
            installer,
            &std::env::temp_dir().join("umm-updates"),
            progress,
        )
    }

    /// A game whose mods are still deployed (its journal there), if any.
    pub fn deployed_game(&self) -> Option<String> {
        self.data()
            .games_with_data()
            .into_iter()
            .find(|g| self.data().game(g).journal_path().exists())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use umm_sources::net::FakeHttp;

    #[test]
    fn builds_run_where_cargo_made_them_are_development_builds() {
        for (exe, dev) in [
            (r"C:\src\umm\target\debug\umm-app.exe", true),
            (r"C:\src\umm\target\release\umm-app.exe", true),
            (
                r"C:\src\umm\target\x86_64-pc-windows-msvc\release\umm.exe",
                true,
            ),
            ("/home/me/umm/target/release/umm", true),
            (
                r"C:\Users\me\AppData\Local\Universal Mod Manager\umm-app.exe",
                false,
            ),
            (r"C:\Program Files\Universal Mod Manager\umm-app.exe", false),
            // A release folder of one's own, not Cargo's.
            (r"D:\release\umm-app.exe", false),
            ("umm", false),
        ] {
            let exe = exe.replace(['\\', '/'], std::path::MAIN_SEPARATOR_STR);
            assert_eq!(in_cargo_target(Path::new(&exe)), dev, "{exe}");
        }
        // The tests themselves are a debug build.
        assert!(is_dev_build());
    }

    #[test]
    fn the_pre_release_channel_offers_the_newest_release_of_either_kind() {
        let pre = |tag: &str, prerelease: bool, draft: bool| {
            serde_json::json!({
                "tag_name": tag, "body": tag, "html_url": "https://github.com/x/releases/1",
                "draft": draft, "prerelease": prerelease, "assets": []
            })
        };
        let list = serde_json::json!([
            pre("v1.2.0", false, true),
            pre("v1.1.0-beta.2", true, false),
            pre("v1.0.1", false, false),
            pre("nightly", true, false),
        ]);
        let http = FakeHttp::default().with(RELEASES_LIST, list.to_string());
        // The draft is no release; the beta is newer than 1.0.1.
        let r = check(&http, "1.0.0", true, false).unwrap().unwrap();
        assert_eq!(r.version, "1.1.0-beta.2");
        // The stable channel: 1.0.1.
        assert_eq!(
            check(&http, "1.0.0", false, false)
                .unwrap()
                .unwrap()
                .version,
            "1.0.1"
        );
        // Running the beta already, or 1.1.0 itself: nothing newer.
        assert!(check(&http, "1.1.0-beta.2", true, false).unwrap().is_none());
        assert!(check(&http, "1.1.0", true, false).unwrap().is_none());
    }

    #[test]
    fn the_notes_cover_every_release_since_the_one_running() {
        let r = |tag: &str, prerelease: bool| {
            serde_json::json!({
                "tag_name": tag, "body": format!("In {tag}"), "html_url": "https://github.com/x/releases/1",
                "draft": false, "prerelease": prerelease, "assets": []
            })
        };
        // Not in order, as a list may come.
        let list = serde_json::json!([
            r("v1.0.1", false),
            r("v1.2.0", false),
            r("v1.2.0-beta.1", true),
            r("v1.0.0", false),
            r("v1.1.0", false),
        ]);
        let http = FakeHttp::default().with(RELEASES_LIST, list.to_string());
        let got = check(&http, "1.0.0", false, false).unwrap().unwrap();
        assert_eq!(got.version, "1.2.0");
        let versions: Vec<&str> = got.notes.iter().map(|n| n.version.as_str()).collect();
        assert_eq!(versions, ["1.2.0", "1.1.0", "1.0.1"]);
        assert_eq!(got.notes[1].text, "In v1.1.0");
        // With pre-releases, the beta in its place.
        let got = check(&http, "1.1.0", true, false).unwrap().unwrap();
        let versions: Vec<&str> = got.notes.iter().map(|n| n.version.as_str()).collect();
        assert_eq!(versions, ["1.2.0", "1.2.0-beta.1"]);
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(compare_versions("0.10.0", "0.9.9"), Some(Ordering::Greater));
        assert_eq!(compare_versions("v1.0", "1.0.0"), Some(Ordering::Equal));
        assert_eq!(
            compare_versions("1.0.0-beta.1", "1.0.0"),
            Some(Ordering::Less)
        );
        assert_eq!(compare_versions("1.0.0", "0.4.0"), Some(Ordering::Greater));
        assert_eq!(compare_versions("x", "1.0"), None);
    }

    fn release(tag: &str, assets: serde_json::Value) -> String {
        serde_json::json!({
            "tag_name": tag, "body": "Fixes", "html_url": "https://github.com/x/releases/1",
            "draft": false, "prerelease": false, "assets": assets
        })
        .to_string()
    }

    #[test]
    fn a_newer_release_is_offered_with_its_installer_checked() {
        let body = b"installer bytes";
        let digest = format!("sha256:{}", crate::digest::sha256_hex(body));
        let assets = serde_json::json!([
            {"name": "Universal Mod Manager_9.0.0_x64_en-US.msi", "browser_download_url": "https://dl/msi", "size": 3},
            {"name": "Universal.Mod.Manager_9.0.0_x64-webview2-setup.exe", "browser_download_url": "https://dl/webview2", "size": 150},
            {"name": "Universal Mod Manager_9.0.0_x64-setup.exe", "browser_download_url": "https://dl/setup", "size": 15, "digest": digest},
            {"name": "universal-mod-manager_9.0.0_amd64.AppImage", "browser_download_url": "https://dl/appimage", "size": 3}
        ]);
        let http = FakeHttp::default()
            .with(RELEASES_LIST, format!("[{}]", release("v9.0.0", assets)))
            .with("https://dl/setup", body.to_vec());
        let r = check(&http, "0.4.0", false, false).unwrap().unwrap();
        assert_eq!(r.version, "9.0.0");
        assert_eq!(r.notes[0].text, "Fixes");
        if cfg!(windows) {
            let i = r.installer.unwrap();
            assert_eq!(i.url, "https://dl/setup");
            // A build that comes with WebView2 updates with the installer that brings it.
            let w = check(&http, "0.4.0", false, true).unwrap().unwrap();
            assert_eq!(w.installer.unwrap().url, "https://dl/webview2");
            let tmp = tempfile::tempdir().unwrap();
            let path = download(&http, &i, tmp.path(), &mut |_, _| {}).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), body);
            // A tampered or truncated download is refused and removed.
            http.set("https://dl/setup", b"other".to_vec());
            assert!(download(&http, &i, tmp.path(), &mut |_, _| {}).is_err());
            assert!(!path.exists());
        } else {
            assert!(r.installer.is_none());
        }
        // Not newer: nothing.
        assert!(check(&http, "9.0.0", false, false).unwrap().is_none());
    }
}
