//! Unity Doorstop, which starts BepInEx and Unity Mod Manager: the builds it can start and its
//! launch flags.

/// What UMM knows about a loader kind that can be pointed at a folder outside the game
/// (Unity Doorstop). Only the proxy DLL and its config then go into the game folder; the
/// loader's own tree and every mod under it live in a per-profile runtime folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoorstopLoader {
    /// Top-level folders that live in the runtime folder instead of the game folder.
    pub runtime_dirs: &'static [&'static str],
    /// The builds the loader comes in; which one a profile has is read from its files.
    pub builds: &'static [DoorstopTarget],
    /// What the profile is missing without it, as the user knows it.
    pub name: &'static str,
}

/// The loaders UMM can start through Doorstop, told apart by the assembly Doorstop loads:
/// BepInEx builds, and Unity Mod Manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorstopTarget {
    /// BepInEx 5, for Mono Unity games.
    V5,
    /// BepInEx 6 for Mono Unity games.
    V6Mono,
    /// BepInEx 6 for IL2CPP Unity games; runs on the .NET runtime in the pack's `dotnet/`.
    V6Il2cpp,
    /// Unity Mod Manager (its Thunderstore build), which reads mods from `UMM/Mods/` beside
    /// its own `UMM/Core/`.
    UnityModManager,
}

impl DoorstopTarget {
    /// The assembly Doorstop loads, relative to the runtime folder.
    pub fn target(self) -> &'static str {
        match self {
            DoorstopTarget::V5 => "BepInEx/core/BepInEx.Preloader.dll",
            DoorstopTarget::V6Mono => "BepInEx/core/BepInEx.Unity.Mono.Preloader.dll",
            DoorstopTarget::V6Il2cpp => "BepInEx/core/BepInEx.Unity.IL2CPP.dll",
            DoorstopTarget::UnityModManager => "UMM/Core/UnityModManager.dll",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DoorstopTarget::V5 => "BepInEx 5",
            DoorstopTarget::V6Mono => "BepInEx 6 (Mono)",
            DoorstopTarget::V6Il2cpp => "BepInEx 6 (IL2CPP)",
            DoorstopTarget::UnityModManager => "Unity Mod Manager",
        }
    }
}

/// The IL2CPP build's .NET runtime, relative to the runtime folder.
pub const CORECLR_PATH: &str = "dotnet/coreclr.dll";
pub const CORLIB_DIR: &str = "dotnet";
/// Doorstop 4 flags for the .NET runtime that IL2CPP builds load.
pub const DOORSTOP_CORECLR_FLAG: &str = "--doorstop-clr-runtime-coreclr-path";
pub const DOORSTOP_CORLIB_FLAG: &str = "--doorstop-clr-corlib-dir";

/// Doorstop 4 command-line flags (BepInEx 5.4.22 and later ship Doorstop 4).
pub const DOORSTOP_ENABLED_FLAG: &str = "--doorstop-enabled";
pub const DOORSTOP_TARGET_FLAG: &str = "--doorstop-target-assembly";
/// Doorstop 3 spellings (BepInEx 5 before 5.4.22).
pub const DOORSTOP3_ENABLED_FLAG: &str = "--doorstop-enable";
pub const DOORSTOP3_TARGET_FLAG: &str = "--doorstop-target";

/// Unity Doorstop's own files, which go into the game folder with Unity Mod Manager.
pub const DOORSTOP_FILES: &[&str] = &["winhttp.dll", "doorstop_config.ini", ".doorstop_version"];
