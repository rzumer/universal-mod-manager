//! Getting mods: from Thunderstore, Nexus Mods, GameBanana and the Steam Workshop (clients
//! in `umm_sources`), from the user's Downloads folder and from mod sites' install links,
//! and sharing profiles with r2modman.

pub mod downloads;
pub mod gamebanana;
pub mod link;
pub mod nexus;
pub mod share;
pub mod ts;
pub mod workshop;
mod workshop_collections;

/// What installing a file from a mod site (Nexus Mods, GameBanana) did.
#[derive(Debug, Clone)]
pub struct SiteInstallReport {
    pub meta: umm_store::ModMeta,
    /// The install replaced an earlier version of this file (an update).
    pub replaced: bool,
    /// The game's game on the site (`[nexus] domain`, `[gamebanana] game`) was set by this
    /// install.
    pub game_set: bool,
}

/// Refuses a download that is not an archive UMM opens. `name`: the download's, for the
/// message.
pub(crate) fn check_archive(archive: &std::path::Path, name: &str) -> crate::Result<()> {
    if umm_store::archive_kind(archive).is_none() {
        return Err(crate::CoreError::Invalid(format!(
            "{name} is not an archive UMM can open (.zip, .7z or .rar)"
        )));
    }
    Ok(())
}

/// A game's name as sites are matched by it: its letters and digits, in lower case.
pub(crate) fn name_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
