//! A Windows game run through Proton: the DLL its mod loader replaces, and paths as Wine
//! sees them.

use super::*;

/// The DLL a mod loader replaces, which Wine loads instead of its own only when told to.
pub(super) fn proton_override(i: &dyn Started) -> Option<&'static str> {
    i.proton_dll()
}

/// System DLLs that mod loaders imported as mods stand in for (UE4SS's `dwmapi.dll`, an ASI
/// loader's `dinput8.dll`).
const PROXY_DLLS: &[&str] = &[
    "dwmapi",
    "dinput8",
    "version",
    "winmm",
    "winhttp",
    "xinput1_3",
    "dsound",
];

/// The proxy DLL a deploy put in the game folder, if any: Wine loads it only when told to.
pub(super) fn deployed_proxy(journal: &Journal) -> Option<&'static str> {
    journal.ops.iter().find_map(|o| {
        let path = match o {
            umm_deploy::Op::Add { path, .. } | umm_deploy::Op::Replace { path, .. } => path,
            _ => return None,
        };
        let name = path.file_name()?.to_lowercase();
        let stem = name.strip_suffix(".dll")?;
        PROXY_DLLS.iter().copied().find(|d| *d == stem)
    })
}

/// A path as a Windows program run through Wine sees it: Wine's `Z:` drive is the Linux
/// file system's root.
pub(crate) fn wine_path(p: &Path) -> String {
    format!("Z:{}", p.display().to_string().replace('/', "\\"))
}
