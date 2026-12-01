//! G3MTool (github.com/y114git/G3MTool, GPL-3.0): a command-line tool for GameMaker data
//! files, which merges several mods' changes to the same data file resource by resource. The
//! G3M and Deltamod managers use it the same way. UMM downloads one pinned release the first
//! time it needs it, checks it against the checksum below, and keeps it in its `tools`
//! folder; it runs as a separate program.

use crate::tools::{Asset, Pinned};
use crate::{CoreError, Result, Session};
use std::fs;
use std::path::{Path, PathBuf};
use umm_store::fsutil::IoCtx;

const fn asset(file: &'static str, sha256: &'static str, size: u64) -> Option<Asset> {
    Some(Asset { file, sha256, size })
}

/// This platform's archive of the command-line build.
#[cfg(all(windows, target_arch = "x86_64"))]
const ASSET: Option<Asset> = asset(
    "G3MTool-CLI-Windows-x64-1.3.7.zip",
    "a02a75d29be8a07d78f3b398b082f649eba77865bb5e290dd9fcc518c6003b57",
    51_591_160,
);
#[cfg(all(windows, target_arch = "aarch64"))]
const ASSET: Option<Asset> = asset(
    "G3MTool-CLI-Windows-arm64-1.3.7.zip",
    "258c998e3f0c9e6849fcdf0b69622b1e638ed6c22a0b5c56677076cb895c247a",
    49_040_072,
);
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const ASSET: Option<Asset> = asset(
    "G3MTool-CLI-Linux-x64-1.3.7.zip",
    "517e889e54c8f971f5149b341f0e72cb13d3de70921f2d02f23ae03744aac5dc",
    56_904_155,
);
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const ASSET: Option<Asset> = asset(
    "G3MTool-CLI-Linux-arm64-1.3.7.zip",
    "c5d4091c43c4f4be4a89e79004413603096d2731e2972582be8177ade2a3c136",
    53_912_536,
);
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const ASSET: Option<Asset> = asset(
    "G3MTool-CLI-macOS-arm64-1.3.7.zip",
    "4cd232c38c6604d647c548381b07dbf3b697f6a377f885c98177476bd5bfde4b",
    50_263_499,
);
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const ASSET: Option<Asset> = asset(
    "G3MTool-CLI-macOS-x64-1.3.7.zip",
    "e72f398a0109468a86134b1dd7d40ca992ad21f98307d231dc63720d8bc3132c",
    54_740_243,
);
#[cfg(not(any(
    all(windows, any(target_arch = "x86_64", target_arch = "aarch64")),
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(
        target_os = "macos",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
)))]
const ASSET: Option<Asset> = None;

/// The release UMM uses (its command-line build's version is 1.3.7).
const G3MTOOL: Pinned = Pinned {
    id: "g3mtool",
    name: "G3MTool",
    repo: "y114git/G3MTool",
    release: "2026.11.25",
    version: "1.3.7",
    licence: "GPL-3.0",
    asset: ASSET,
    exe: if cfg!(windows) {
        "G3MTool.exe"
    } else {
        "G3MTool"
    },
};

/// The last lines of a program's output, for an error message.
fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    all[all.len().saturating_sub(lines)..].join(" / ")
}

impl Session {
    /// G3MTool, downloaded the first time and checked against its pinned checksum.
    pub(crate) fn g3mtool(&self, progress: &mut dyn FnMut(&str)) -> Result<PathBuf> {
        if G3MTOOL.installed(self.data.root()).is_none() {
            progress("Downloading G3MTool, which merges mods' changes to GameMaker data files");
        }
        self.pinned_tool(&G3MTOOL, &mut |_| {})
    }

    /// Merges `inputs` (xdelta patches or data files, each made from `original`; later ones
    /// win where they change the same thing) into the data file `out`, with G3MTool.
    /// Returns what it printed.
    pub(crate) fn g3m_merge(
        &self,
        original: &Path,
        inputs: &[PathBuf],
        out: &Path,
        progress: &mut dyn FnMut(&str),
    ) -> Result<String> {
        let mut args: Vec<std::ffi::OsString> =
            vec!["patch".into(), "merge".into(), original.into()];
        args.extend(inputs.iter().map(|i| i.as_os_str().to_owned()));
        args.extend([
            "--properties".into(),
            "--apply".into(),
            out.as_os_str().to_owned(),
        ]);
        self.run_g3mtool(&args, out, "merge them", progress)
    }

    /// Applies a G3M patch (`.g3mpatch`) or an UndertaleModTool script (`.csx`) to the data
    /// file `data`, writing the result to `out`, with G3MTool. Returns what it printed.
    pub(crate) fn g3m_apply(
        &self,
        data: &Path,
        patch: &Path,
        out: &Path,
        progress: &mut dyn FnMut(&str),
    ) -> Result<String> {
        let args: Vec<std::ffi::OsString> = vec![
            "patch".into(),
            "apply".into(),
            data.into(),
            patch.into(),
            out.into(),
        ];
        self.run_g3mtool(&args, out, "apply it", progress)
    }

    /// Runs G3MTool with `args`, which write the data file `out`; `what` names the job for
    /// an error ("merge them").
    fn run_g3mtool(
        &self,
        args: &[std::ffi::OsString],
        out: &Path,
        what: &str,
        progress: &mut dyn FnMut(&str),
    ) -> Result<String> {
        let exe = self.g3mtool(progress)?;
        if let Some(p) = out.parent() {
            fs::create_dir_all(p).ctx(|| format!("creating {}", p.display()))?;
        }
        let _ = fs::remove_file(out);
        let mut cmd = std::process::Command::new(&exe);
        cmd.args(args)
            .current_dir(exe.parent().unwrap_or(Path::new(".")))
            .stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window from the app.
            cmd.creation_flags(0x0800_0000);
        }
        let output = cmd
            .output()
            .map_err(|e| CoreError::Invalid(format!("could not run G3MTool: {e}")))?;
        let text = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if !output.status.success() || !out.is_file() {
            let why = if text.contains("normally this indicates that the source file is incorrect")
            {
                "a patch was not made for the game's own file".to_string()
            } else {
                tail(&text, 3)
            };
            return Err(CoreError::Invalid(format!(
                "G3MTool could not {what}: {why}"
            )));
        }
        Ok(text)
    }
}
