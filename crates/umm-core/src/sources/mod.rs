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
