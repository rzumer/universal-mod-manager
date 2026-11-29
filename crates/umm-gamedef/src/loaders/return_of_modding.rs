//! Return of Modding (Risk of Rain Returns, and Hades II as Hell2Modding), given the folder
//! holding its own as a launch argument.

use super::LoaderKind;
use crate::kind::rule;
use crate::{Inject, InstallRule};

/// Loader kind for Return of Modding.
pub const ROM_KIND: &str = "return-of-modding";
/// Its folder (mods, their data and configs) in the runtime folder, which the flag names the
/// parent of.
pub const ROM_DIR: &str = "ReturnOfModding";
pub const ROM_ROOT_FLAG: &str = "--rom_modding_root_folder";
/// Its proxy DLLs, next to the game's exe: `version.dll` for Return of Modding, `d3d12.dll`
/// for Hell2Modding.
pub const ROM_PROXIES: &[&str] = &["version.dll", "d3d12.dll"];
const ROM_CONFIG: &str = "ReturnOfModding/config/**";

pub struct ReturnOfModding;

impl LoaderKind for ReturnOfModding {
    fn kinds(&self) -> &'static [&'static str] {
        &[ROM_KIND]
    }

    fn name(&self) -> &'static str {
        "Return of Modding"
    }

    fn inject(&self) -> Inject {
        Inject::Args
    }

    fn runtime_dirs(&self) -> &'static [&'static str] {
        &[ROM_DIR]
    }

    /// Its proxy stays at the game folder's root (moved next to the exe at deploy), its
    /// folders keep their place, and anything else is a mod in its own folder under
    /// `plugins/`.
    fn install_rules(&self, _kind: &str) -> Vec<InstallRule> {
        vec![
            rule("version.dll", ""),
            rule("d3d12.dll", ""),
            rule("ReturnOfModding/**", "ReturnOfModding/"),
            rule("plugins/**", "ReturnOfModding/plugins/"),
            rule("plugins_data/**", "ReturnOfModding/plugins_data/"),
            rule("config/**", "ReturnOfModding/config/"),
            rule("**", "ReturnOfModding/plugins/{mod}/"),
        ]
    }

    fn config(&self) -> Option<&'static str> {
        Some(ROM_CONFIG)
    }
}
