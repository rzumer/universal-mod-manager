//! Getting mods: from Thunderstore, Nexus Mods, GameBanana, mod.io and the Steam Workshop (clients
//! in `umm_sources`), from the user's Downloads folder and from mod sites' install links,
//! and sharing profiles with r2modman.

pub mod about;
pub mod downloads;
pub mod gamebanana;
pub mod link;
pub mod modio;
pub mod nexus;
pub mod requires;
pub mod share;
pub mod sitepages;
pub mod ts;
pub mod workshop;
mod workshop_collections;
mod workshop_requirements;

/// What installing a file from a mod site (Nexus Mods, GameBanana, mod.io) did.
#[derive(Debug, Clone)]
pub struct SiteInstallReport {
    pub meta: umm_store::ModMeta,
    /// The install replaced an earlier version of this file (an update).
    pub replaced: bool,
    /// The game's game on the site (`[nexus] domain`, `[gamebanana] game`, `[modio] game`) was set by this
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

/// Download progress for `progress`: a line as it starts, then lines in MB, one a megabyte
/// and the last. `label` names the download, `size` its size when the server does not say.
pub(crate) fn download_progress<'a>(
    label: &'a str,
    size: Option<u64>,
    progress: &'a mut dyn FnMut(&str),
) -> impl FnMut(u64, Option<u64>) + 'a {
    let mut last = 0u64;
    let mut started = false;
    move |got, total| {
        if !started {
            started = true;
            progress(&format!("Downloading {label}"));
        }
        if got > last && (got >= last + (1 << 20) || Some(got) == total) {
            last = got;
            let mb = |n: u64| format!("{:.1}", n as f64 / f64::from(1 << 20));
            progress(&match total.or(size) {
                Some(t) => format!("Downloading {label}: {} of {} MB", mb(got), mb(t)),
                None => format!("Downloading {label}: {} MB", mb(got)),
            });
        }
    }
}

/// A game's name as sites are matched by it: its letters and digits, in lower case.
pub(crate) fn name_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
