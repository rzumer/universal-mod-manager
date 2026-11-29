//! The mod loaders UMM can set a game up with, one module each: what a game definition says
//! about each (its kinds, how it is started, which of its folders live outside the game, the
//! install rules for its mods). What UMM does with one at launch is in `umm-core`'s
//! `loaders` module; adding a loader means a module in each and a line in each list.

pub mod bepinex;
pub mod bepisloader;
pub mod doorstop;
pub mod gdweave;
pub mod godotml;
pub mod lovely;
pub mod me3;
pub mod melonloader;
pub mod mio;
pub mod northstar;
pub mod return_of_modding;
pub mod rivet;
pub mod shimloader;
pub mod smapi;
pub mod unity_mod_manager;

use crate::{Inject, InstallRule};
use doorstop::DoorstopLoader;

/// A mod loader UMM knows. Every method but [`kinds`], [`name`], [`inject`],
/// [`runtime_dirs`] and [`install_rules`] has a default.
///
/// [`kinds`]: LoaderKind::kinds
/// [`name`]: LoaderKind::name
/// [`inject`]: LoaderKind::inject
/// [`runtime_dirs`]: LoaderKind::runtime_dirs
/// [`install_rules`]: LoaderKind::install_rules
pub trait LoaderKind: Sync {
    /// The loader kinds it is (a definition's `[loader] kind`, as Thunderstore names them):
    /// MelonLoader is two. The first is its own.
    fn kinds(&self) -> &'static [&'static str];

    fn key(&self) -> &'static str {
        self.kinds()[0]
    }

    /// Its name as people know it.
    fn name(&self) -> &'static str;

    /// How UMM starts it: through Unity Doorstop, or with launch arguments.
    fn inject(&self) -> Inject;

    /// For one started through Doorstop: its builds and folders.
    fn doorstop(&self) -> Option<DoorstopLoader> {
        None
    }

    /// Top-level folders that live in each profile's runtime folder instead of the game
    /// folder: the loader's own and its mods'.
    fn runtime_dirs(&self) -> &'static [&'static str];

    /// Install rules for its mods imported from files rather than Thunderstore. `kind`: which
    /// of its [`kinds`](LoaderKind::kinds).
    fn install_rules(&self, kind: &str) -> Vec<InstallRule>;

    /// Its settings (a glob), which it writes while playing: kept as written rather than set
    /// aside as changes to mod files.
    fn config(&self) -> Option<&'static str> {
        None
    }

    /// The oldest version of its package that works for `kind`.
    fn min_version(&self, _kind: &str) -> Option<&'static str> {
        None
    }
}

/// Every loader, in the order they are listed.
pub static LOADERS: &[&dyn LoaderKind] = &[
    &bepinex::BepInEx,
    &unity_mod_manager::UnityModManager,
    &shimloader::Shimloader,
    &melonloader::MelonLoader,
    &lovely::Lovely,
    &gdweave::GDWeave,
    &godotml::GodotML,
    &return_of_modding::ReturnOfModding,
    &northstar::Northstar,
    &mio::Mio,
    &rivet::Rivet,
    &bepisloader::BepisLoader,
    &smapi::Smapi,
    &me3::Me3,
];

/// The loader a kind is, if UMM knows it.
pub fn loader_kind(kind: &str) -> Option<&'static dyn LoaderKind> {
    LOADERS.iter().copied().find(|l| l.kinds().contains(&kind))
}

/// Thunderstore mod loaders UMM can set a game up with, and how each is injected.
pub fn thunderstore_inject(kind: &str) -> Option<Inject> {
    loader_kind(kind).map(|l| l.inject())
}

/// A loader kind's name as people know it.
pub fn loader_name(kind: &str) -> &str {
    loader_kind(kind).map_or(kind, |l| l.name())
}

/// The oldest version of a loader kind's package that works for it.
pub fn min_loader_version(kind: &str) -> Option<&'static str> {
    loader_kind(kind).and_then(|l| l.min_version(kind))
}

/// The kinds started one way, for messages.
pub(crate) fn kinds_injected(inject: Inject) -> Vec<&'static str> {
    LOADERS
        .iter()
        .filter(|l| l.inject() == inject)
        .flat_map(|l| l.kinds().iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loader_kinds_are_distinct() {
        let mut kinds: Vec<_> = LOADERS.iter().flat_map(|l| l.kinds().iter()).collect();
        let n = kinds.len();
        kinds.sort();
        kinds.dedup();
        assert_eq!(kinds.len(), n);
    }

    #[test]
    fn doorstop_loaders_have_doorstop_builds() {
        for l in LOADERS {
            assert_eq!(
                l.inject() == Inject::Doorstop,
                l.doorstop().is_some(),
                "{}",
                l.key()
            );
        }
    }
}
