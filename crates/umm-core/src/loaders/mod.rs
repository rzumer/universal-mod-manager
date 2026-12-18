//! One module per mod loader, for what UMM does with it at deploy and launch: checking the
//! profile has it, placing its files, and how it is started. What a game definition says of
//! each is `umm-gamedef`'s [`LoaderKind`]; each loader here is that crate's type, with
//! [`LoaderIntegration`] added. Adding a loader means a module in each crate and a line in
//! each list.

mod bepinex;
mod bepisloader;
mod doorstop;
mod gdweave;
mod godotml;
mod lovely;
pub(crate) mod me3;
mod melonloader;
mod mio;
mod northstar;
mod return_of_modding;
mod rivet;
mod shimloader;
mod smapi;
mod unity_mod_manager;

// What the launch tests start the game with.
#[cfg(test)]
pub(crate) use bepisloader::BepisLoaderStart;
#[cfg(test)]
pub(crate) use doorstop::Doorstop;
#[cfg(test)]
pub(crate) use godotml::{godotml_built_in, GodotMLStart};
#[cfg(test)]
pub(crate) use lovely::LovelyStart;
#[cfg(test)]
pub(crate) use me3::Me3Start;
#[cfg(test)]
pub(crate) use melonloader::MelonLoaderStart;
#[cfg(test)]
pub(crate) use return_of_modding::RomStart;
#[cfg(test)]
pub(crate) use shimloader::ShimloaderStart;
#[cfg(test)]
pub(crate) use smapi::SmapiStart;

use crate::{CoreError, Result, Session};
use std::path::{Path, PathBuf};
use umm_deploy::{Plan, PlannedFile};
use umm_gamedef::{CompiledDef, GameDef, LoaderKind, RelPath};
use umm_store::{GameDir, Placement};

/// What UMM does with a loader at deploy.
pub(crate) trait LoaderIntegration: LoaderKind {
    /// Checks the profile has the loader and shapes the deploy's plan for it (its proxy moved
    /// next to the game's exe, say): how it is then started. `root` is the game folder.
    fn prepare(
        &self,
        s: &Session,
        def: &CompiledDef,
        plan: &mut Plan,
        root: &Path,
    ) -> Result<Injection>;

    /// For a loader that reads each mod from a folder of its own, its files directly in it:
    /// where a mod's folder starts among its files (`rels`, paths in the mod). `None`: the
    /// general suggestion applies.
    fn mod_root(&self, _rels: &[RelPath]) -> Option<Option<Placement>> {
        None
    }
}

/// How a profile's loader is started, as found when deploying.
pub(crate) type Injection = Box<dyn Started>;

/// A loader as a deploy found it, ready to start the game with. Every method but
/// [`args`](Started::args) has a default that does nothing.
pub(crate) trait Started {
    /// The game's launch arguments that start it, its folders in `rt`.
    fn args(&self, rt: &RuntimePaths) -> Result<Vec<String>>;

    /// The proxy DLL the game's exe loads it through, as the plan has it (`winhttp.dll`):
    /// it must be built for the exe's architecture.
    fn proxy(&self) -> Option<&'static str> {
        None
    }

    /// The system DLL Wine must be told to load the game folder's copy of, which it would
    /// otherwise pass over for its own: the proxy's.
    fn proton_dll(&self) -> Option<&'static str> {
        self.proxy().and_then(|p| p.strip_suffix(".dll"))
    }

    /// The loader's own exe in the game folder, started in place of the game's (it starts
    /// the game itself, with the loader in it): SMAPI's.
    fn program(&self) -> Option<RelPath> {
        None
    }

    /// A program of the system's (outside the game folder) started in place of the game,
    /// which starts it with the loader in it, under Proton too: me3. Its [`args`] are its own,
    /// with the system's paths; the game's arguments follow a `--`.
    ///
    /// [`args`]: Started::args
    fn external(&self) -> Option<PathBuf> {
        None
    }

    /// The folder of the game's real exe, when it is not the launch exe's (an Unreal game's):
    /// the game looks for `steam_appid.txt` there too.
    fn exe_dir(&self) -> Option<RelPath> {
        None
    }

    /// Whether one of its runtime folder's files goes to the game folder for this session
    /// instead (the Godot Mod Loader's own, for a game without it built in).
    fn in_game(&self, _file: &PlannedFile) -> bool {
        false
    }

    /// Once its runtime folder (`dir`) is in line with the profile.
    fn synced(&mut self, _dir: &Path) -> Result<()> {
        Ok(())
    }

    /// Once the profile's files are in the game folder (`root`).
    fn deployed(&self, _s: &Session, _game: &GameDir, _root: &Path, _profile: &str) {}
}

/// Paths in a profile's runtime folder as the game is given them.
pub(crate) struct RuntimePaths<'a> {
    pub dir: &'a Path,
    /// Run through Proton: Wine's paths.
    pub proton: bool,
}

impl RuntimePaths<'_> {
    /// The runtime folder itself.
    pub fn root(&self) -> String {
        self.native(self.dir)
    }

    /// A path in the runtime folder (`/`-separated).
    pub fn path(&self, rel: &str) -> String {
        self.native(&RelPath::parse(rel).expect("valid path").to_path(self.dir))
    }

    fn native(&self, p: &Path) -> String {
        if self.proton {
            crate::launch::wine_path(p)
        } else {
            crate::launch::native_path(p)
        }
    }
}

/// Every loader UMM starts.
static LOADERS: &[&dyn LoaderIntegration] = &[
    &umm_gamedef::loaders::bepinex::BepInEx,
    &umm_gamedef::loaders::unity_mod_manager::UnityModManager,
    &umm_gamedef::loaders::shimloader::Shimloader,
    &umm_gamedef::loaders::melonloader::MelonLoader,
    &umm_gamedef::loaders::lovely::Lovely,
    &umm_gamedef::loaders::gdweave::GDWeave,
    &umm_gamedef::loaders::godotml::GodotML,
    &umm_gamedef::loaders::return_of_modding::ReturnOfModding,
    &umm_gamedef::loaders::northstar::Northstar,
    &umm_gamedef::loaders::mio::Mio,
    &umm_gamedef::loaders::rivet::Rivet,
    &umm_gamedef::loaders::bepisloader::BepisLoader,
    &umm_gamedef::loaders::smapi::Smapi,
    &umm_gamedef::loaders::me3::Me3,
];

/// What UMM does with a loader `umm-gamedef` knows.
pub(crate) fn integration(kind: &dyn LoaderKind) -> &'static dyn LoaderIntegration {
    LOADERS
        .iter()
        .copied()
        .find(|l| l.key() == kind.key())
        .unwrap_or_else(|| panic!("loader \"{}\" has no integration", kind.key()))
}

/// The error for a profile without its loader.
fn missing(name: &str) -> CoreError {
    CoreError::Invalid(format!(
        "the profile has no {name}; install it from the Thunderstore tab (it also comes with any mod that needs it)"
    ))
}

/// Whether the plan has a file at `path` (any case).
fn has(files: &[PlannedFile], path: &str) -> bool {
    files
        .iter()
        .any(|f| f.target.as_str().eq_ignore_ascii_case(path))
}

/// A Windows executable's CPU architecture, from its PE header: `Some(true)` for 64-bit,
/// `Some(false)` for 32-bit, `None` when it cannot tell.
pub(crate) fn is_64_bit(path: &Path) -> Option<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut b = [0u8; 4];
    f.seek(SeekFrom::Start(0x3c)).ok()?;
    f.read_exact(&mut b).ok()?;
    let pe = u32::from_le_bytes(b) as u64;
    let mut h = [0u8; 6];
    f.seek(SeekFrom::Start(pe)).ok()?;
    f.read_exact(&mut h).ok()?;
    if &h[..4] != b"PE\0\0" {
        return None;
    }
    match u16::from_le_bytes([h[4], h[5]]) {
        0x8664 | 0xaa64 => Some(true),
        0x14c => Some(false),
        _ => None,
    }
}

/// Doorstop's proxy DLLs: whichever the pack ships goes next to the game exe.
pub(crate) const DOORSTOP_PROXIES: &[&str] = &["winhttp.dll", "version.dll", "winmm.dll"];

/// The one of `names` the plan has at the game folder's root, as `names` spells it.
pub(crate) fn root_proxy(files: &[PlannedFile], names: &[&'static str]) -> Option<&'static str> {
    names.iter().copied().find(|n| {
        files
            .iter()
            .any(|f| f.target.depth() == 1 && f.target.as_str().eq_ignore_ascii_case(n))
    })
}

/// Refuses a loader's proxy DLL (`proxy`, at the game folder's root or next to its exe)
/// built for the other architecture than the game: Windows would skip it without a word, the
/// game would start, and no mod would load. `exe` is the game's exe in the game folder
/// (`root`).
pub(crate) fn check_proxy_architecture(
    files: &[PlannedFile],
    proxy: &str,
    root: &Path,
    exe: &RelPath,
    game: &str,
) -> Result<()> {
    let Some(game_64) = is_64_bit(&exe.to_path(root)) else {
        return Ok(());
    };
    let exe_dir = exe.parent();
    for f in files {
        let name = f.target.as_str();
        let beside = f.target.depth() == 1 || f.target.parent() == exe_dir;
        if !beside
            || !f
                .target
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(proxy))
        {
            continue;
        }
        if let Some(proxy_64) = is_64_bit(&f.source) {
            if proxy_64 != game_64 {
                let bits = |b: bool| if b { "64-bit" } else { "32-bit" };
                return Err(CoreError::Invalid(format!(
                    "the mod loader pack's {name} (from {}) is {}, but {game} is {}: Windows would not load it and no mod would run. Use a {} pack",
                    f.owner,
                    bits(proxy_64),
                    bits(game_64),
                    bits(game_64)
                )));
            }
        }
    }
    Ok(())
}

/// Moves the files named `names` at the game folder's root next to the game's exe, when the
/// exe is in a subfolder (a proxy DLL loads from there). Whether any was found.
pub(crate) fn place_by_exe(def: &GameDef, files: &mut [PlannedFile], names: &[&str]) -> bool {
    let exe_dir = def
        .launch
        .as_ref()
        .and_then(|l| RelPath::parse(&l.exe).ok())
        .and_then(|e| e.parent())
        .filter(|p| !p.is_root());
    let mut found = false;
    for f in files.iter_mut() {
        let name = f.target.as_str();
        if f.target.depth() != 1 || !names.iter().any(|p| name.eq_ignore_ascii_case(p)) {
            continue;
        }
        found = true;
        if let Some(dir) = &exe_dir {
            f.target = dir.join(&f.target);
        }
    }
    found
}

/// Whether `file` has `needle` in it, read a piece at a time.
pub(crate) fn file_contains(file: &Path, needle: &[u8]) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(file) else {
        return false;
    };
    let mut buf = vec![0u8; 1 << 20];
    let mut carry: Vec<u8> = Vec::new();
    loop {
        let n = match f.read(&mut buf) {
            Ok(0) | Err(_) => return false,
            Ok(n) => n,
        };
        carry.extend_from_slice(&buf[..n]);
        if carry.windows(needle.len()).any(|w| w == needle) {
            return true;
        }
        let keep = carry.len().saturating_sub(needle.len() - 1);
        carry.drain(..keep);
    }
}

/// The game's exe, in the game folder `root`.
fn game_exe(def: &GameDef, root: &Path) -> Option<PathBuf> {
    def.launch
        .as_ref()
        .and_then(|l| RelPath::parse(&l.exe).ok())
        .map(|e| e.to_path(root))
}
